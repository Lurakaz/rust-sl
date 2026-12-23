//! Startup arguments (`ServerStatic.ProcessServerArgs`, `StartupArgs`).
use std::path::PathBuf;

#[derive(Debug, Default, Clone)]
pub struct Args {
    pub raw: Vec<String>,
    /// `-port<N>` (required for a dedicated server).
    pub port: Option<u16>,
    pub port_invalid: bool,
    /// `-appdatapath <dir>`.
    pub app_data_path: Option<PathBuf>,
    /// `-configpath <dir>`.
    pub config_path: Option<PathBuf>,
    pub disable_config_validation: bool,
    pub keep_session: bool,
    pub heartbeat: bool,
    pub stdout: bool,
    /// `-console<port>` (LocalAdmin TCP console).
    pub console_port: Option<u16>,
    /// `-key<path>` (FileConsole, which this server does not have).
    pub key_file: Option<String>,
    /// `-id<pid>` (LocalAdmin process watched for exit).
    pub process_id: Option<u32>,
    pub tx_buffer: Option<i32>,
    pub rx_buffer: Option<i32>,
}

impl Args {
    pub fn parse(raw: Vec<String>) -> Self {
        let mut a = Args { raw: raw.clone(), ..Default::default() };
        let mut i = 0;
        while i < raw.len() {
            let t = raw[i].as_str();
            let next = raw.get(i + 1);
            match t {
                "-nographics" => {}
                "-keepsession" => a.keep_session = true,
                "-heartbeat" => a.heartbeat = true,
                "-disableconfigvalidation" => a.disable_config_validation = true,
                "-stdout" if a.port.is_none() && a.console_port.is_none() && a.key_file.is_none() => a.stdout = true,
                "-appdatapath" if next.is_some() => {
                    a.app_data_path = next.map(PathBuf::from);
                    i += 1;
                }
                "-configpath" if next.is_some() => {
                    a.config_path = next.map(PathBuf::from);
                    i += 1;
                }
                "-txbuffer" if next.and_then(|n| n.parse::<i32>().ok()).is_some() => {
                    a.tx_buffer = next.and_then(|n| n.parse().ok());
                    i += 1;
                }
                "-rxbuffer" if next.and_then(|n| n.parse::<i32>().ok()).is_some() => {
                    a.rx_buffer = next.and_then(|n| n.parse().ok());
                    i += 1;
                }
                _ if t.starts_with("-key") && t.len() > 4 && a.port.is_none() && !a.stdout && a.console_port.is_none() => {
                    a.key_file = Some(t[4..].to_string());
                }
                _ if t.starts_with("-console") && !a.stdout && a.key_file.is_none() => {
                    a.console_port = t[8..].parse().ok();
                }
                _ if t.starts_with("-id") && a.process_id.is_none() => a.process_id = t[3..].parse().ok(),
                _ if t.starts_with("-port") && a.port.is_none() && !a.port_invalid => match t[5..].parse() {
                    Ok(p) => a.port = Some(p),
                    Err(_) => a.port_invalid = true,
                },
                _ => {}
            }
            i += 1;
        }
        a
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_localadmin_style() {
        let a = Args::parse(["-batchmode", "-nographics", "-port7777", "-console12345", "-id999", "-appdatapath", "C:/x"].map(String::from).to_vec());
        assert_eq!(a.port, Some(7777));
        assert_eq!(a.console_port, Some(12345));
        assert_eq!(a.process_id, Some(999));
        assert_eq!(a.app_data_path, Some(PathBuf::from("C:/x")));
    }
}
