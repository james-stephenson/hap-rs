//! TLV8 as the camera settings use it: nested items, and lists of items of one type kept apart by a separator.

use super::Error;

/// The separator between two items of a list.
const SEPARATOR: u8 = 0x00;

/// The items of one level, in order, with the fragments of long values joined.
pub(crate) struct Items(Vec<(u8, Vec<u8>)>);

impl Items {
    pub fn decode(mut data: &[u8]) -> Result<Items, Error> {
        let mut items: Vec<(u8, Vec<u8>)> = Vec::new();
        // Only a fragment of 255 bytes is continued by the next item of its type.
        let mut full = false;
        while !data.is_empty() {
            let [kind, length, rest @ ..] = data else {
                return Err(Error::Truncated);
            };
            let (value, rest) = rest
                .split_at_checked(usize::from(*length))
                .ok_or(Error::Truncated)?;
            match items.last_mut() {
                Some((last, joined)) if full && last == kind => joined.extend_from_slice(value),
                _ => items.push((*kind, value.to_vec())),
            }
            full = *length == u8::MAX;
            data = rest;
        }
        Ok(Items(items))
    }

    pub fn get(&self, kind: u8) -> Option<&[u8]> {
        self.0
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, value)| value.as_slice())
    }

    /// Every item of one type, such as the entries of a list.
    pub fn all(&self, kind: u8) -> impl Iterator<Item = &[u8]> {
        self.0
            .iter()
            .filter(move |(k, _)| *k == kind)
            .map(|(_, value)| value.as_slice())
    }

    pub fn required(&self, kind: u8) -> Result<&[u8], Error> {
        self.get(kind).ok_or(Error::Missing(kind))
    }

    pub fn nested(&self, kind: u8) -> Result<Items, Error> {
        Items::decode(self.required(kind)?)
    }

    /// A value of exactly `N` bytes, if the item is there.
    pub fn array<const N: usize>(&self, kind: u8) -> Result<Option<[u8; N]>, Error> {
        self.get(kind)
            .map(|value| value.try_into().map_err(|_| Error::Invalid(kind)))
            .transpose()
    }

    pub fn required_array<const N: usize>(&self, kind: u8) -> Result<[u8; N], Error> {
        self.array(kind)?.ok_or(Error::Missing(kind))
    }

    pub fn byte(&self, kind: u8) -> Result<Option<u8>, Error> {
        Ok(self.array::<1>(kind)?.map(|[byte]| byte))
    }

    pub fn required_byte(&self, kind: u8) -> Result<u8, Error> {
        self.byte(kind)?.ok_or(Error::Missing(kind))
    }

    pub fn u16(&self, kind: u8) -> Result<Option<u16>, Error> {
        Ok(self.array(kind)?.map(u16::from_le_bytes))
    }

    pub fn u32(&self, kind: u8) -> Result<Option<u32>, Error> {
        Ok(self.array(kind)?.map(u32::from_le_bytes))
    }
}

/// Builds one level of TLV8.
#[derive(Default)]
pub(crate) struct Writer(Vec<u8>);

impl Writer {
    pub fn item(mut self, kind: u8, value: &[u8]) -> Self {
        if value.is_empty() {
            self.0.extend([kind, 0]);
        }
        for fragment in value.chunks(usize::from(u8::MAX)) {
            // A chunk is at most 255 bytes long.
            self.0.extend([kind, fragment.len() as u8]);
            self.0.extend_from_slice(fragment);
        }
        self
    }

    /// Items of one type, with a separator between each two.
    pub fn list<V: AsRef<[u8]>>(mut self, kind: u8, values: impl IntoIterator<Item = V>) -> Self {
        for (index, value) in values.into_iter().enumerate() {
            if index > 0 {
                self.0.extend([SEPARATOR, 0]);
            }
            self = self.item(kind, value.as_ref());
        }
        self
    }

    pub fn finish(self) -> Vec<u8> {
        self.0
    }
}
