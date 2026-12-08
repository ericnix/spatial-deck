//! Configurações persistidas do shell.
//!
//! Fonte única em `~/.config/spatial-deck/settings.json`. O frontend guarda
//! uma cópia em `localStorage` apenas como cache/fallback; ao conectar, pede
//! `SettingsRequest` e reenvia o que só existia no navegador (migração).

use std::{fs, path::PathBuf};

use common::IpcMessage;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    #[serde(default)]
    pub theme: Option<String>,
    /// Layout da barra como JSON opaco (quem entende é o frontend).
    #[serde(default)]
    pub bar: Option<Value>,
    #[serde(default)]
    pub night_light: bool,
    /// Agendamento do night light (janela `night_on`..`night_off`, HH:MM).
    #[serde(default)]
    pub night_auto: bool,
    #[serde(default = "default_night_on")]
    pub night_on: String,
    #[serde(default = "default_night_off")]
    pub night_off: String,
    /// Bloqueia a tela após N minutos sem input (0 = desligado).
    #[serde(default)]
    pub lock_after_minutes: u32,
    /// Papel de parede (JSON opaco: url, mode e geometria).
    #[serde(default)]
    pub wallpaper: Option<Value>,
}

fn default_night_on() -> String {
    "19:00".to_owned()
}

fn default_night_off() -> String {
    "07:00".to_owned()
}

/// `HH:MM` de 00:00 a 23:59.
fn valid_hhmm(value: &str) -> bool {
    let mut parts = value.split(':');
    let (Some(h), Some(m), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    // `HH:MM` sempre com dois dígitos (é o que o <input type="time"> emite).
    if h.len() != 2 || m.len() != 2 {
        return false;
    }
    match (h.parse::<u32>(), m.parse::<u32>()) {
        (Ok(h), Ok(m)) => h < 24 && m < 60,
        _ => false,
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: None,
            bar: None,
            night_light: false,
            night_auto: false,
            night_on: default_night_on(),
            night_off: default_night_off(),
            lock_after_minutes: 0,
            wallpaper: None,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        Self::path()
            .and_then(|path| fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        match serde_json::to_string_pretty(self) {
            Ok(text) => {
                if let Err(error) = fs::write(&path, text) {
                    tracing::warn!(%error, "falha ao gravar settings.json");
                }
            }
            Err(error) => tracing::warn!(%error, "falha ao serializar settings"),
        }
    }

    pub fn state(&self) -> IpcMessage {
        IpcMessage::SettingsState {
            theme: self.theme.clone(),
            bar: self.bar.clone(),
            night_light: self.night_light,
            night_auto: self.night_auto,
            night_on: self.night_on.clone(),
            night_off: self.night_off.clone(),
            lock_after_minutes: self.lock_after_minutes,
            wallpaper: self.wallpaper.clone(),
        }
    }

    /// Aplica uma configuração. Devolve `false` para chave/valor desconhecido.
    pub fn set(&mut self, key: &str, value: &Value) -> bool {
        match key {
            "theme" => {
                if value.is_null() {
                    self.theme = None;
                    true
                } else {
                    match value.as_str() {
                        Some(theme) => {
                            self.theme = Some(theme.to_owned());
                            true
                        }
                        None => false,
                    }
                }
            }
            "bar" => {
                if value.is_null() {
                    self.bar = None;
                    true
                } else if value.is_object() {
                    self.bar = Some(value.clone());
                    true
                } else {
                    false
                }
            }
            "night-light" => match value.as_bool() {
                Some(enabled) => {
                    self.night_light = enabled;
                    true
                }
                None => false,
            },
            "night-auto" => match value.as_bool() {
                Some(enabled) => {
                    self.night_auto = enabled;
                    true
                }
                None => false,
            },
            "night-on" => match value.as_str() {
                Some(time) if valid_hhmm(time) => {
                    self.night_on = time.to_owned();
                    true
                }
                _ => false,
            },
            "night-off" => match value.as_str() {
                Some(time) if valid_hhmm(time) => {
                    self.night_off = time.to_owned();
                    true
                }
                _ => false,
            },
            "wallpaper" => {
                if value.is_null() {
                    self.wallpaper = None;
                    true
                } else if value.is_object() {
                    self.wallpaper = Some(value.clone());
                    true
                } else {
                    false
                }
            }
            "lock-after" => match value.as_u64() {
                Some(minutes) if minutes <= 1440 => {
                    self.lock_after_minutes = minutes as u32;
                    true
                }
                _ => false,
            },
            _ => false,
        }
    }

    fn path() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join("spatial-deck").join("settings.json"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_known_keys() {
        let mut settings = Settings::default();
        assert!(settings.set("theme", &serde_json::json!("nord")));
        assert_eq!(settings.theme.as_deref(), Some("nord"));

        assert!(settings.set("night-auto", &serde_json::json!(true)));
        assert!(settings.night_auto);

        assert!(settings.set("night-on", &serde_json::json!("21:45")));
        assert_eq!(settings.night_on, "21:45");
        assert!(!settings.set("night-on", &serde_json::json!("25:00")));
        assert!(!settings.set("night-on", &serde_json::json!("9:5")));
        assert!(!settings.set("night-off", &serde_json::json!("nope")));
        assert_eq!(settings.night_off, "07:00");

        assert!(settings.set("theme", &Value::Null));
        assert_eq!(settings.theme, None);

        assert!(settings.set("bar", &serde_json::json!({ "hour24": false })));
        assert_eq!(
            settings.bar,
            Some(serde_json::json!({ "hour24": false }))
        );

        assert!(settings.set("night-light", &serde_json::json!(true)));
        assert!(settings.night_light);

        assert!(settings.set("lock-after", &serde_json::json!(5)));
        assert_eq!(settings.lock_after_minutes, 5);
        assert!(settings.set("lock-after", &serde_json::json!(0)));
        assert_eq!(settings.lock_after_minutes, 0);

        assert!(!settings.set("theme", &serde_json::json!(3)));
        assert!(!settings.set("bar", &serde_json::json!("não é objeto")));
        assert!(!settings.set("night-light", &serde_json::json!("sim")));
        assert!(settings.set("wallpaper", &serde_json::json!({ "url": "/wallpaper/a.jpg", "mode": "cover" })));
        assert!(settings.wallpaper.is_some());
        assert!(settings.set("wallpaper", &Value::Null));
        assert_eq!(settings.wallpaper, None);
        assert!(!settings.set("wallpaper", &serde_json::json!("x")));

        assert!(!settings.set("lock-after", &serde_json::json!(-1)));
        assert!(!settings.set("lock-after", &serde_json::json!(1441)));
        assert!(!settings.set("inexistente", &serde_json::json!(1)));
    }

    #[test]
    fn state_round_trips_through_json() {
        let settings = Settings {
            theme: Some("minimalist".into()),
            bar: Some(serde_json::json!({ "hour24": true, "modules": [] })),
            night_light: false,
            night_auto: true,
            night_on: "22:00".into(),
            night_off: "06:00".into(),
            lock_after_minutes: 10,
            wallpaper: Some(serde_json::json!({ "url": "/wallpaper/a.jpg", "mode": "tile" })),
        };
        let json = serde_json::to_string(&settings).unwrap();
        let restored: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(restored, settings);

        let state = settings.state();
        let json = state.to_json().unwrap();
        assert!(json.contains("\"type\":\"settings_state\""));
        assert_eq!(IpcMessage::from_json(&json).unwrap(), state);
    }

    #[test]
    fn missing_file_defaults() {
        assert_eq!(Settings::default().state(), Settings::default().state());
    }
}
