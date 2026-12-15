use core::error;
use std::{
    fs::File,
    io::{Cursor, Read},
    num::NonZeroU32,
};

use base64::{Engine as _, engine::general_purpose};
use pumpkin_config::{BASIC_CONFIG, BasicConfiguration};
use pumpkin_protocol::{
    CURRENT_MC_PROTOCOL, Players, StatusResponse, Version,
    client::{config::CPluginMessage, status::CStatusResponse},
    codec::{Codec, var_int::VarInt},
};

use super::CURRENT_MC_VERSION;

const DEFAULT_ICON: &[u8] = include_bytes!("../../../assets/default_icon.png");

fn load_icon_from_bytes(png_data: &[u8]) -> Result<String, Box<dyn error::Error>> {
    assert!(!png_data.is_empty(), "PNG data is empty");
    let icon = png::Decoder::new(Cursor::new(&png_data));
    let reader = icon.read_info()?;
    let info = reader.info();
    assert!(info.width == 64, "Icon width must be 64");
    assert!(info.height == 64, "Icon height must be 64");

    // Reader consumes the image. Once we verify dimensions, we want to encode the entire raw image
    let mut result = "data:image/png;base64,".to_owned();
    general_purpose::STANDARD.encode_string(png_data, &mut result);
    Ok(result)
}

pub struct CachedStatus {
    status_response: StatusResponse,
    // We cache the json response here so we don't parse it every time someone makes a status request.
    // Keep in mind that we must parse this again when the StatusResponse changes, which usually happen when a player joins or leaves.
    status_response_json: String,
    icon_bytes: Option<Box<[u8]>>,
}

pub struct CachedBranding {
    /// Cached server brand buffer so we don't have to rebuild them every time a player joins
    cached_server_brand: Box<[u8]>,
}

impl CachedBranding {
    pub fn new() -> Self {
        let cached_server_brand = Self::build_brand();
        Self {
            cached_server_brand,
        }
    }
    pub fn get_branding(&self) -> CPluginMessage<'_> {
        CPluginMessage::new("minecraft:brand", &self.cached_server_brand)
    }
    const BRAND: &str = "Pumpkin";
    const BRAND_BYTES: &[u8] = Self::BRAND.as_bytes();

    fn build_brand() -> Box<[u8]> {
        let mut buf = Vec::new();
        VarInt(Self::BRAND.len() as i32).encode(&mut buf).unwrap();
        buf.extend_from_slice(Self::BRAND_BYTES);
        buf.into_boxed_slice()
    }
}

impl CachedStatus {
    #[must_use]
    pub fn new() -> Self {
        let (status_response, icon_bytes) = Self::build_response_with_icon(&BASIC_CONFIG);
        let status_response_json = serde_json::to_string(&status_response)
            .expect("Failed to parse status response into JSON");

        Self {
            status_response,
            status_response_json,
            icon_bytes,
        }
    }

    pub fn icon_bytes(&self) -> Option<&[u8]> {
        self.icon_bytes.as_deref()
    }

    pub fn motd(&self) -> &str {
        &self.status_response.description
    }

    pub fn get_status(&self) -> CStatusResponse<'_> {
        CStatusResponse::new(&self.status_response_json)
    }

    // TODO: Player samples
    pub fn add_player(&mut self) {
        let status_response = &mut self.status_response;
        if let Some(players) = &mut status_response.players {
            players.online += 1;
        }

        self.status_response_json = serde_json::to_string(&status_response)
            .expect("Failed to parse status response into JSON");
    }

    pub fn remove_player(&mut self) {
        let status_response = &mut self.status_response;
        if let Some(players) = &mut status_response.players {
            players.online -= 1;
        }

        self.status_response_json = serde_json::to_string(&status_response)
            .expect("Failed to parse status response into JSON");
    }

    pub fn build_response(config: &BasicConfiguration) -> StatusResponse {
        Self::build_response_with_icon(config).0
    }

    fn build_response_with_icon(
        config: &BasicConfiguration,
    ) -> (StatusResponse, Option<Box<[u8]>>) {
        let mut raw_icon: Option<Box<[u8]>> = None;
        let favicon = if config.use_favicon {
            let icon_path = &config.favicon_path;
            log::debug!("Loading server favicon from '{icon_path}'");
            let file_bytes = File::open(icon_path).and_then(|mut file| {
                let mut buf = Vec::new();
                file.read_to_end(&mut buf)?;
                Ok(buf)
            });
            match file_bytes
                .map_err(|e| -> Box<dyn error::Error> { Box::new(e) })
                .and_then(|buf| {
                    let encoded = load_icon_from_bytes(&buf)?;
                    Ok((encoded, buf.into_boxed_slice()))
                })
                .or_else(|err| {
                    if let Some(io_err) = err.downcast_ref::<std::io::Error>() {
                        if io_err.kind() == std::io::ErrorKind::NotFound {
                            log::info!("Favicon '{icon_path}' not found; using default icon.");
                        } else {
                            log::error!(
                                "Unable to load favicon at '{icon_path}': I/O error - {io_err}; using default icon.",
                            );
                        }
                    } else {
                        log::error!(
                            "Unable to load favicon at '{icon_path}': other error - {err}; using default icon.",
                        );
                    }
                    let encoded = load_icon_from_bytes(DEFAULT_ICON)?;
                    Ok::<_, Box<dyn error::Error>>((
                        encoded,
                        DEFAULT_ICON.to_vec().into_boxed_slice(),
                    ))
                }) {
                Ok((result, bytes)) => {
                    raw_icon = Some(bytes);
                    Some(result)
                }
                Err(err) => {
                    log::warn!("Failed to load default icon: {err}");
                    None
                }
            }
        } else {
            log::info!("Not using a server favicon");
            None
        };

        (
            StatusResponse {
                version: Some(Version {
                    name: CURRENT_MC_VERSION.into(),
                    protocol: NonZeroU32::from(CURRENT_MC_PROTOCOL).get(),
                }),
                players: Some(Players {
                    max: config.max_players,
                    online: 0,
                    sample: vec![],
                }),
                description: config.motd.clone(),
                favicon,
                enforce_secure_chat: false,
            },
            raw_icon,
        )
    }
}

impl Default for CachedStatus {
    fn default() -> Self {
        Self::new()
    }
}
