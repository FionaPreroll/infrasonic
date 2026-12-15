# infrasonic-subsonic

Typed async client for the [Subsonic](http://www.subsonic.org/pages/api.jsp) and
[OpenSubsonic](https://opensubsonic.netlify.app/) API.

The client is runtime agnostic apart from `reqwest`: on native targets the caller must run it
inside a Tokio runtime, on `wasm32` it uses the browser's `fetch`.

```rust,no_run
# async fn demo() -> infrasonic_subsonic::Result<()> {
use infrasonic_subsonic::{Auth, Client};
let client = Client::new(
    "https://music.example.com",
    Auth::Token { username: "me".into(), password: "secret".into() },
)?;
let info = client.connect().await?;
println!("connected to {:?} {}", info.server_type, info.version);
# Ok(()) }
```

Part of [infrasonic](https://github.com/FionaPreroll/infrasonic), a music player for Subsonic
servers and local music on Android, the web, the desktop and the terminal. The API follows what
the players need and may change between minor versions.

Licensed under [GPL-3.0-only](LICENSE).
