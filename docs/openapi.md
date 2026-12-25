# HTTP APIs

For a repository that serves an HTTP API. This file belongs to base-template; change it there ([templates.md](templates.md)). A command, a library, or a program with another protocol, such as HomeKit or MCP, has no use for it.

## The contract

- **`openapi.json` at the top of the repository** describes the whole API with [OpenAPI](https://spec.openapis.org/oas/latest.html) 3.1. It is committed, and that is what turns on the checks below.
- **It is generated from the code,** or the code from it, and never kept in step by hand. `make check`, or what the repository has for it, fails when the two differ.
- `info.version` is the version of the program. The release writes it, in `scripts/release-version.sh`.

## How an API is written

- Each operation has an `operationId`. It is unique and never changes, because programs are generated from it.
- Each operation has a summary, what it answers when it works, and the errors that a client can do something about.
- **Errors have one form** in the whole API, with a code that a program can read and a message for a person. The codes are listed.
- Every field has a type, and a description when its name does not say everything. What is required is marked.
- The path starts with the major version of the API: `/v1/`. It changes only when old clients cannot be served any more.
- What is needed to call it is under `securitySchemes`. An example has no real token, name or address.
- A list that can grow has pages from the start.
- Something that goes is marked `deprecated` in one release, with what replaces it, and removed in a later one.

## What is enforced

| Rule | Where |
| --- | --- |
| The version of OpenAPI, unique operationIds, summaries and answers | `conventional`, on every pull request |
| A change that breaks a client has `!` in the title. [oasdiff](https://github.com/oasdiff/oasdiff) compares the contract with `main`: a removed call or field, a new required one, another type | `conventional`, on every pull request |
| The contract is attached to the release, as `NAME-VERSION.openapi.json` | The Release workflow |

To check before a push: `python3 .github/check_api.py`, and with `oasdiff` installed also `--base origin/main --title "..."`.
