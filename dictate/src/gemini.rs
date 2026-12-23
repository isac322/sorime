//! Connection to the Gemini Live API in transcription mode.

use crate::config::{Config, Sensitivity};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fmt::Display, time::Duration};
use tokio::{net::TcpStream, time::timeout};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{self, Message, client::IntoClientRequest, http::HeaderValue},
};

pub type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

const OPEN_LIMIT: Duration = Duration::from_secs(10);
const SETUP_LIMIT: Duration = Duration::from_secs(15);
/// A frame that takes longer to hand to the kernel is stuck in a dead connection.
const SEND_LIMIT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum Error {
    /// Retrying does not help.
    Refused(String),
    Lost(String),
}

impl Error {
    pub fn message(&self) -> &str {
        match self {
            Self::Refused(m) | Self::Lost(m) => m,
        }
    }
}

fn lost(e: impl Display) -> Error {
    Error::Lost(e.to_string())
}

impl From<tungstenite::Error> for Error {
    fn from(e: tungstenite::Error) -> Self {
        match &e {
            tungstenite::Error::Http(r) if matches!(r.status().as_u16(), 400 | 401 | 403 | 404) => {
                Self::Refused(format!("HTTP {}", r.status()))
            }
            _ => lost(e),
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ServerMessage {
    setup_complete: Option<Value>,
    pub go_away: Option<Value>,
    pub server_content: Content,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Content {
    pub interim_input_transcription: Transcription,
    pub input_transcription: Transcription,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Transcription {
    pub text: String,
}

fn setup(config: &Config) -> Value {
    let mut transcription = json!({ "languageCodes": config.languages });
    if !config.vocabulary.is_empty() {
        transcription["customVocabulary"] = json!(config.vocabulary);
    }
    let mut detection = json!({});
    let mut sensitivity = |key: &str, prefix: &str, value| match value {
        Sensitivity::Default => {}
        Sensitivity::Low => detection[key] = json!(format!("{prefix}_SENSITIVITY_LOW")),
        Sensitivity::High => detection[key] = json!(format!("{prefix}_SENSITIVITY_HIGH")),
    };
    sensitivity("startOfSpeechSensitivity", "START", config.start_sensitivity);
    sensitivity("endOfSpeechSensitivity", "END", config.end_sensitivity);
    if let Some(ms) = config.silence_ms {
        detection["silenceDurationMs"] = json!(ms);
    }
    if let Some(ms) = config.prefix_padding_ms {
        detection["prefixPaddingMs"] = json!(ms);
    }
    json!({ "setup": {
        "model": format!("models/{}", config.model),
        "generationConfig": { "responseModalities": ["TEXT"] },
        "inputAudioTranscription": transcription,
        "realtimeInputConfig": { "automaticActivityDetection": detection },
    }})
}

pub async fn send(ws: &mut Socket, message: Message) -> Result<(), Error> {
    timeout(SEND_LIMIT, ws.send(message)).await.map_err(|_| lost("timed out"))??;
    Ok(())
}

pub async fn send_json(ws: &mut Socket, value: Value) -> Result<(), Error> {
    send(ws, Message::text(value.to_string())).await
}

/// The next frame. None: a control frame without content.
pub async fn receive(ws: &mut Socket) -> Result<Option<ServerMessage>, Error> {
    let frame = ws.next().await.ok_or_else(|| lost("connection closed"))??;
    match frame {
        Message::Text(_) | Message::Binary(_) => serde_json::from_slice(&frame.into_data()).map(Some).map_err(lost),
        Message::Close(Some(f)) => {
            let reason = format!("{} ({})", f.reason, u16::from(f.code));
            Err(if u16::from(f.code) == 1008 { Error::Refused(reason) } else { Error::Lost(reason) })
        }
        Message::Close(None) => Err(lost("connection closed")),
        _ => Ok(None),
    }
}

/// Connects and waits until the server has accepted the settings.
pub async fn connect(config: &Config, api_key: &str) -> Result<Socket, Error> {
    // Fails only if it was installed before.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let refused = |e: &dyn Display| Error::Refused(e.to_string());
    let mut request = config.url.as_str().into_client_request().map_err(|e| refused(&e))?;
    let mut key = HeaderValue::from_str(api_key).map_err(|e| refused(&e))?;
    key.set_sensitive(true);
    request.headers_mut().insert("x-goog-api-key", key);
    let (mut ws, _) = timeout(OPEN_LIMIT, connect_async(request)).await.map_err(|_| lost("timed out"))??;
    send_json(&mut ws, setup(config)).await?;
    let accepted = async {
        loop {
            match receive(&mut ws).await {
                Ok(Some(m)) if m.setup_complete.is_some() => return Ok(()),
                Ok(_) => {}
                // 1007: the server does not accept a setting.
                Err(Error::Lost(m)) if m.ends_with("(1007)") => return Err(Error::Refused(m)),
                Err(e) => return Err(e),
            }
        }
    };
    timeout(SETUP_LIMIT, accepted).await.map_err(|_| lost("timed out"))??;
    Ok(ws)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_contains_only_chosen_settings() {
        let mut config = Config::default();
        let s = &setup(&config)["setup"];
        assert!(s["inputAudioTranscription"].get("customVocabulary").is_none());
        assert_eq!(s["realtimeInputConfig"]["automaticActivityDetection"], json!({}));
        config.vocabulary = vec!["GitHub".into()];
        config.end_sensitivity = Sensitivity::Low;
        config.silence_ms = Some(900);
        let s = &setup(&config)["setup"];
        assert_eq!(s["inputAudioTranscription"]["customVocabulary"], json!(["GitHub"]));
        assert_eq!(
            s["realtimeInputConfig"]["automaticActivityDetection"],
            json!({ "endOfSpeechSensitivity": "END_SENSITIVITY_LOW", "silenceDurationMs": 900 })
        );
    }
}
