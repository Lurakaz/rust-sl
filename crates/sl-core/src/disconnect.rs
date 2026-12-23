//! Disconnect payloads for established clients (`NetworkManagerUtils.DisconnectResponses`).
use sl_netlib::NetDataWriter;

/// `KickedResponse.Id`.
pub const KICKED_ID: u8 = 10;
/// `RejectionReason.Redirect`.
pub const REDIRECT_ID: u8 = 16;
/// Message the client treats as "reconnect in 2.5 s" (`NewConnectionLoadingOperation`).
pub const RETRY_REQUESTED: &str = "RETRY_REQUESTED";

/// `DisconnectResponseRegistry.Write(KickedResponse(message))`.
pub fn kicked(message: &str) -> Vec<u8> {
    let mut w = NetDataWriter::new();
    w.put_u8(KICKED_ID);
    // NetDataWriter.Put(string) caps at MaxStringLength; longer kick messages are cut.
    if w.try_put_str(message).is_err() {
        let mut end = 65_534.min(message.len());
        while !message.is_char_boundary(end) {
            end -= 1;
        }
        w.put_str(&message[..end]);
    }
    w.into_inner()
}

/// `RedirectedResponse(port)`.
pub fn redirected(port: u16) -> Vec<u8> {
    let mut w = NetDataWriter::new();
    w.put_u8(REDIRECT_ID);
    w.put_u16(port);
    w.into_inner()
}
