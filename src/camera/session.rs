//! The life of a live stream: a controller sets up endpoints, starts the stream and ends it.

use std::{io, sync::Arc};

use async_trait::async_trait;
use log::{debug, error};
use serde_json::json;

use super::{
    CryptoSuite, Endpoint, SelectedStreamConfiguration, SetupEndpointsRequest,
    SetupEndpointsResponse, SetupStatus, StreamCommand, StreamingStatus,
    SupportedAudioStreamConfiguration, SupportedVideoStreamConfiguration,
    supported_rtp_configuration, tlv8::Writer,
};
use crate::{
    characteristic::HapCharacteristic,
    service::camera_stream_management::CameraStreamManagementService,
};

/// Where a prepared stream is sent from.
#[derive(Clone, Copy, Debug)]
pub struct PreparedStream {
    /// The camera's address, and the ports it sends from and receives on.
    pub accessory: Endpoint,
    pub video_ssrc: u32,
    pub audio_ssrc: u32,
}

/// The application's side of a live stream: it sends the media.
#[async_trait]
pub trait StreamHandler: Send + Sync {
    /// Gets ready to stream to the controller in the request, and says from where.
    async fn prepare(&self, request: &SetupEndpointsRequest) -> io::Result<PreparedStream>;

    /// Starts sending, encrypted with the request's keys, as the controller selected.
    async fn start(
        &self,
        request: &SetupEndpointsRequest,
        selected: &SelectedStreamConfiguration,
    ) -> io::Result<()>;

    /// Changes a running stream, usually its bit rate or size.
    async fn reconfigure(&self, selected: &SelectedStreamConfiguration) -> io::Result<()>;

    /// Ends a stream that was prepared, whether or not it started.
    async fn stop(&self, session_id: [u8; 16]);
}

struct Session {
    /// The connection that set the stream up. The stream ends with it.
    connection: u64,
    request: SetupEndpointsRequest,
    started: bool,
}

/// The one stream of a camera stream management service.
///
/// A camera accessory holds one, calls [`configure`](Self::configure) once, and passes on
/// [`HapAccessory::written`](crate::accessory::HapAccessory::written) and
/// [`HapAccessory::connection_ended`](crate::accessory::HapAccessory::connection_ended).
pub struct StreamSessions {
    handler: Arc<dyn StreamHandler>,
    session: Option<Session>,
}

/// Sets a TLV8 characteristic.
async fn set(characteristic: &mut dyn HapCharacteristic, bytes: Vec<u8>) -> io::Result<()> {
    characteristic
        .set_value(json!(bytes))
        .await
        .map_err(io::Error::other)
}

/// Reads what a controller wrote to a TLV8 characteristic.
async fn get(characteristic: &mut dyn HapCharacteristic) -> io::Result<Vec<u8>> {
    let value = characteristic.get_value().await.map_err(io::Error::other)?;
    serde_json::from_value(value).map_err(io::Error::other)
}

fn invalid(error: super::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

/// The answer to a setup that cannot be taken: the session and why, nothing else.
fn refusal(session_id: [u8; 16], status: SetupStatus) -> Vec<u8> {
    Writer::default()
        .item(1, &session_id)
        .item(2, &[status as u8])
        .finish()
}

impl StreamSessions {
    pub fn new(handler: Arc<dyn StreamHandler>) -> StreamSessions {
        StreamSessions {
            handler,
            session: None,
        }
    }

    /// Publishes what the camera offers, with `AES_CM_128_HMAC_SHA1_80`.
    pub async fn configure(
        &self,
        service: &mut CameraStreamManagementService,
        video: &SupportedVideoStreamConfiguration,
        audio: &SupportedAudioStreamConfiguration,
    ) -> io::Result<()> {
        set(
            &mut service.supported_video_stream_configuration,
            video.encode(),
        )
        .await?;
        set(
            &mut service.supported_audio_stream_configuration,
            audio.encode(),
        )
        .await?;
        let suites = supported_rtp_configuration(&[CryptoSuite::AesCm128HmacSha1_80]);
        set(&mut service.supported_rtp_configuration, suites).await?;
        set(
            &mut service.streaming_status,
            StreamingStatus::Available.encode(),
        )
        .await
    }

    /// Acts on a controller's write to the service; writes to anything else are ignored.
    pub async fn written(
        &mut self,
        service: &mut CameraStreamManagementService,
        iid: u64,
        connection: u64,
    ) -> io::Result<()> {
        if iid == service.setup_endpoint.get_id() {
            self.set_up(service, connection).await
        } else if iid == service.selected_stream_configuration.get_id() {
            self.select(service).await
        } else {
            Ok(())
        }
    }

    /// Stops the stream if this connection set it up.
    pub async fn connection_ended(
        &mut self,
        service: &mut CameraStreamManagementService,
        connection: u64,
    ) {
        if self
            .session
            .as_ref()
            .is_some_and(|s| s.connection == connection)
        {
            if let Err(e) = self.end(service).await {
                error!("ending a camera stream failed: {}", e);
            }
        }
    }

    async fn set_up(
        &mut self,
        service: &mut CameraStreamManagementService,
        connection: u64,
    ) -> io::Result<()> {
        let data = get(&mut service.setup_endpoint).await?;
        let request = SetupEndpointsRequest::decode(&data).map_err(invalid)?;
        let id = request.session_id;

        let taken = self
            .session
            .as_ref()
            .is_some_and(|s| s.connection != connection || s.request.session_id != id);
        if taken {
            return set(&mut service.setup_endpoint, refusal(id, SetupStatus::Busy)).await;
        }
        let prepared = match self.handler.prepare(&request).await {
            Ok(prepared) => prepared,
            Err(e) => {
                error!("preparing a camera stream failed: {}", e);
                return set(&mut service.setup_endpoint, refusal(id, SetupStatus::Error)).await;
            }
        };
        let response = SetupEndpointsResponse {
            session_id: id,
            status: SetupStatus::Success,
            accessory: prepared.accessory,
            // Both directions use the keys the controller chose.
            video: request.video.clone(),
            audio: request.audio.clone(),
            video_ssrc: prepared.video_ssrc,
            audio_ssrc: prepared.audio_ssrc,
        };
        self.session = Some(Session {
            connection,
            request,
            started: false,
        });
        set(&mut service.setup_endpoint, response.encode()).await?;
        set(
            &mut service.streaming_status,
            StreamingStatus::InUse.encode(),
        )
        .await
    }

    async fn select(&mut self, service: &mut CameraStreamManagementService) -> io::Result<()> {
        let data = get(&mut service.selected_stream_configuration).await?;
        let selected = SelectedStreamConfiguration::decode(&data).map_err(invalid)?;
        let Some(session) = self
            .session
            .as_mut()
            .filter(|s| s.request.session_id == selected.session_id)
        else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "no such camera stream session",
            ));
        };
        debug!("camera stream command {:?}", selected.command);
        match selected.command {
            StreamCommand::Start if !session.started => {
                if let Err(e) = self.handler.start(&session.request, &selected).await {
                    self.end(service).await?;
                    return Err(e);
                }
                session.started = true;
                Ok(())
            }
            StreamCommand::Reconfigure if session.started => {
                self.handler.reconfigure(&selected).await
            }
            StreamCommand::End => self.end(service).await,
            _ => Ok(()),
        }
    }

    async fn end(&mut self, service: &mut CameraStreamManagementService) -> io::Result<()> {
        if let Some(session) = self.session.take() {
            self.handler.stop(session.request.session_id).await;
            set(
                &mut service.streaming_status,
                StreamingStatus::Available.encode(),
            )
            .await?;
        }
        Ok(())
    }
}
