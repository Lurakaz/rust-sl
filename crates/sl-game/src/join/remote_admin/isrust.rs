//! `.isrust`: a command of this server only, absent from the original.
use std::sync::OnceLock;

/// CentralProcessor\0\ProcessorNameString of the registry.
#[cfg(windows)]
fn read() -> Option<String> {
    let key = windows_registry::LOCAL_MACHINE.open(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
    key.and_then(|key| key.get_string("ProcessorNameString")).ok()
}
#[cfg(not(windows))]
fn read() -> Option<String> {
    model_name(&std::fs::read_to_string("/proc/cpuinfo").ok()?)
}
/// The first `model name` of /proc/cpuinfo.
#[cfg(any(not(windows), test))]
fn model_name(info: &str) -> Option<String> {
    let mut fields = info.lines().filter_map(|l| l.split_once(':'));
    fields.find(|(key, _)| key.trim() == "model name").map(|(_, name)| name.to_string())
}
fn or_unknown(name: Option<String>) -> String {
    let name = name.unwrap_or_default().trim().to_string();
    if name.is_empty() { "unknown CPU".into() } else { name }
}

pub(super) fn reply() -> String {
    static CPU: OnceLock<String> = OnceLock::new();
    format!("yes! working on a {}", CPU.get_or_init(|| or_unknown(read())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Lobby;

    #[test]
    fn processor_names_are_trimmed_and_have_a_fallback() {
        let info = "processor\t: 0\nmodel\t\t: 97\nmodel name\t: AMD Ryzen 7 7800X3D 8-Core Processor  \nflags\t: fpu\n";
        assert_eq!(or_unknown(model_name(info)), "AMD Ryzen 7 7800X3D 8-Core Processor");
        assert_eq!(or_unknown(model_name("processor : 0\n")), "unknown CPU");
        assert_eq!(or_unknown(Some("  ".into())), "unknown CPU");
    }

    #[tokio::test]
    async fn any_player_can_ask_if_the_server_is_rust() {
        let mut l = Lobby::new(1, Default::default()).await;
        let id = l.players[0];
        assert_eq!(l.world.sessions[&id].permissions, 0);
        let reply = reply();
        assert!(reply.starts_with("yes! working on a ") && reply.trim() == reply && reply.len() > 18, "{reply}");
        #[cfg(windows)]
        assert!(!reply.ends_with("unknown CPU"));
        for line in [".isrust", ".IsRust now"] {
            l.drain();
            l.world.client_command(&mut l.server, id, line);
            let sent = l.outgoing(id, crate::wire::ENVELOPE);
            let [message] = &sent[..] else { panic!("{sent:?}") };
            assert!(message.ends_with(format!("green#{reply}").as_bytes()), "{message:?}");
        }
    }
}
