use serde::Deserialize;
use std::fs;
use std::path::Path;

#[derive(Deserialize, Debug, Clone)]
pub struct Config {
    pub game: GameConfig,
}

#[derive(Deserialize, Debug, Clone)]
pub struct GameConfig {
    pub human_player_color: char,
}

pub fn load_config() -> Result<Config, Box<dyn std::error::Error>> {
    let config_path = Path::new("config.toml");
    if !config_path.exists() {
        return Err("config.toml not found".into());
    }
    let config_content = fs::read_to_string(config_path)?;
    let config: Config = toml::from_str(&config_content)?;
    Ok(config)
}
