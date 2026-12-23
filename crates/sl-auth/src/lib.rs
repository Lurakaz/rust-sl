//! Authentication for the SCP:SL server.
//!
//! - [`ecdsa`]: `Cryptography/ECDSA.cs` (SHA-256withECDSA, DER signatures, PEM SPKI keys).
//! - [`keys`]: central server master key + public key cache (`CentralServerKeyCache.cs`).
//! - [`preauth`]: connection-request gate (`CustomLiteNetLib4MirrorTransport.ProcessConnectionRequest`)
//!   and its periodic cleaner (`IncomingConnectionRateLimitClearer.cs`).

pub mod bans;
pub mod ecdsa;
pub mod keys;
pub mod preauth;
pub mod rejection;

pub use rejection::RejectionReason;
