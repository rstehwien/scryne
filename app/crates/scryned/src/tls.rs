//! The daemon's TLS identity: an ECDSA P-256 key and self-signed
//! certificate made at first start and kept in protected state, and the
//! certificate files a listener may name instead.

use std::io;
use std::path::Path;
use std::sync::Arc;

use rustls::ServerConfig;
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use scryne_protocol::descriptor;
use scryne_protocol::types::{Digest, Time};

use crate::platform;

/// A certificate chain and its key.
pub struct Identity {
    pub chain: Vec<CertificateDer<'static>>,
    pub key: PrivateKeyDer<'static>,
}

impl Identity {
    /// The pin clients check: SHA-256 of the leaf's public key.
    pub fn pin(&self) -> Digest {
        descriptor::pin(&self.chain[0]).expect("the daemon's certificates parse")
    }

    pub fn server_config(&self) -> io::Result<Arc<ServerConfig>> {
        let config = ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(invalid)?
            .with_no_client_auth()
            .with_single_cert(self.chain.clone(), self.key.clone_key())
            .map_err(invalid)?;
        Ok(Arc::new(config))
    }
}

fn invalid(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

/// The generated identity in `state/tls`, made now if it is missing.
pub fn generated(state: &Path, names: &[String], now: &Time) -> io::Result<Identity> {
    let dir = state.join("tls");
    let (key_path, cert_path) = (dir.join("key.der"), dir.join("cert.der"));
    match (platform::read_private(&key_path), platform::read_private(&cert_path)) {
        (Ok(key), Ok(cert)) => Ok(Identity {
            chain: vec![CertificateDer::from(cert)],
            key: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key)),
        }),
        (Err(error), _) | (_, Err(error)) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => {
            let identity = generate(names, now)?;
            platform::write_private(&key_path, identity.key.secret_der())?;
            platform::write_private(&cert_path, &identity.chain[0])?;
            Ok(identity)
        }
    }
}

/// A new key and a certificate for `names`, valid ten years from today.
pub fn generate(names: &[String], now: &Time) -> io::Result<Identity> {
    let mut params = rcgen::CertificateParams::new(names.to_vec()).map_err(invalid)?;
    let date = now.as_str();
    let field = |range: std::ops::Range<usize>| date[range].parse::<i32>().expect("a Time has numeric fields");
    let (year, month, day) = (field(0..4), field(5..7), field(8..10));
    let month = u8::try_from(month).expect("a month fits u8");
    let day = u8::try_from(day.min(28)).expect("a day fits u8");
    params.not_before = rcgen::date_time_ymd(year, month, day);
    params.not_after = rcgen::date_time_ymd(year + 10, month, day);
    params.distinguished_name.push(rcgen::DnType::CommonName, "scryned");
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).map_err(invalid)?;
    let certificate = params.self_signed(&key).map_err(invalid)?;
    Ok(Identity {
        chain: vec![certificate.der().clone()],
        key: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())),
    })
}

/// A listener's PEM chain and key, as `tailscale cert` writes them. The key
/// must pass the protected-storage check.
pub fn from_files(certificate: &Path, key: &Path) -> io::Result<Identity> {
    let chain =
        CertificateDer::pem_file_iter(certificate).map_err(invalid)?.collect::<Result<Vec<_>, _>>().map_err(invalid)?;
    if chain.is_empty() {
        return Err(invalid(format!("{} holds no certificate", certificate.display())));
    }
    let key = PrivateKeyDer::from_pem_slice(&platform::read_private(key)?).map_err(invalid)?;
    Ok(Identity { chain, key })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_generated_identity_is_kept_and_pins_its_public_key() {
        let dir = std::env::temp_dir().join(format!("scryned-tls-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let now = Time::parse("2026-11-25T10:00:00.000Z").unwrap();
        let names = vec!["localhost".to_string(), "127.0.0.1".to_string()];
        let first = generated(&dir, &names, &now).unwrap();
        let again = generated(&dir, &names, &now).unwrap();
        assert_eq!(first.pin(), again.pin());
        first.server_config().unwrap();
        assert_ne!(generate(&names, &now).unwrap().pin(), first.pin());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
