//! FileManager folder resolution and ConfigFile.GetConfigPath, scoped to one server.

use crate::YamlConfig;
use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
};

pub fn strip_path(path: &str) -> String {
    path.replace('"', "")
        .trim()
        .trim_end_matches(['\\', '/'])
        .to_owned()
}

/// `Environment.SpecialFolder.ApplicationData`.
pub fn application_data() -> PathBuf {
    let var = |key| {
        env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if cfg!(windows) {
        if let Some(dir) = var("APPDATA") {
            return dir;
        }
    }
    var("XDG_CONFIG_HOME")
        .or_else(|| var("HOME").map(|dir| dir.join(".config")))
        .unwrap_or_default()
}

#[derive(Clone, Debug)]
pub struct ConfigPaths {
    pub port: u16,
    pub dedicated: bool,
    pub templates: PathBuf,
    app_folder: PathBuf,
    config_folder: Option<PathBuf>,
    gamedir_for_configs: bool,
}

impl ConfigPaths {
    pub fn new(port: u16) -> Self {
        Self {
            port,
            dedicated: true,
            templates: "ConfigTemplates".into(),
            app_folder: application_data().join("SCP Secret Laboratory"),
            config_folder: None,
            gamedir_for_configs: false,
        }
    }

    /// CustomNetworkManager.LoadConfigs checks the working directory first.
    pub fn load_hoster_policy(&mut self, disable_validation: bool) -> io::Result<YamlConfig> {
        let name = "hoster_policy.txt";
        let policy = match [PathBuf::from(name), self.app_folder.join(name)]
            .into_iter()
            .find(|p| p.is_file())
        {
            Some(path) => YamlConfig::load(path, disable_validation)?,
            None => YamlConfig::default(),
        };
        self.refresh_app_folder(&policy);
        Ok(policy)
    }

    pub fn refresh_app_folder(&mut self, policy: &YamlConfig) {
        self.gamedir_for_configs = self.dedicated && policy.get_bool("gamedir_for_configs", false);
        self.reset_app_folder();
    }

    fn reset_app_folder(&mut self) {
        self.app_folder = if self.gamedir_for_configs {
            "AppData".into()
        } else {
            application_data().join("SCP Secret Laboratory")
        };
    }

    pub fn set_app_folder(&mut self, path: &str) {
        let dir = PathBuf::from(strip_path(path));
        if dir.is_dir() {
            self.app_folder = dir;
        } else {
            self.reset_app_folder();
        }
    }

    pub fn set_config_folder(&mut self, path: &str) {
        let dir = PathBuf::from(strip_path(path));
        self.config_folder = dir.is_dir().then_some(dir);
    }

    pub fn get_app_folder(
        &self,
        add_separator: bool,
        server_config: bool,
        central_config: &str,
    ) -> PathBuf {
        let mut dir = if !server_config {
            self.app_folder.clone()
        } else if !central_config.is_empty() {
            self.app_folder.join("config").join(central_config)
        } else if let Some(folder) = &self.config_folder {
            folder.clone()
        } else {
            self.app_folder.join("config").join(if self.dedicated {
                self.port.to_string()
            } else {
                "nondedicated".into()
            })
        };
        if add_separator {
            dir.push("");
        }
        dir
    }

    /// Create a config from its template only if the file does not exist.
    pub fn get_config_path(&self, name: &str) -> io::Result<PathBuf> {
        self.config_path_in(name, "")
    }

    pub fn config_path_in(&self, name: &str, share: &str) -> io::Result<PathBuf> {
        let dir = self.get_app_folder(false, true, share);
        fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{name}.txt"));
        if !path.is_file() {
            let data = fs::read(self.templates.join(format!("{name}.template.txt")))?;
            match fs::File::create_new(&path) {
                Ok(mut file) => file.write_all(&data)?,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && path.is_file() => (),
                Err(e) => return Err(e),
            }
        }
        Ok(path)
    }

    pub fn load_config(&self, name: &str, disable_validation: bool) -> io::Result<YamlConfig> {
        YamlConfig::load_with_templates(
            self.get_config_path(name)?,
            disable_validation,
            &self.templates,
        )
    }

    pub(crate) fn reserved_user_count(&self, share: &str) -> io::Result<usize> {
        let share = if share == "disable" { "" } else { share };
        let path = self
            .get_app_folder(false, true, share)
            .join("UserIDReservedSlots.txt");
        if !path.is_file() {
            return Ok(0);
        }
        let text = fs::read_to_string(path)?;
        Ok(text
            .trim_start_matches('\u{feff}')
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with('#') && line.contains('@'))
            .collect::<std::collections::HashSet<_>>()
            .len())
    }
}
