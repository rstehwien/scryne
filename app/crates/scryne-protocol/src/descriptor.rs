//! The protected endpoint descriptor, and the public-key pin it carries.

use serde::{Deserialize, Serialize};

use crate::types::{Digest, Id, Version};

/// `<daemon-state>/run/endpoint.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Descriptor {
    pub workspace_id: Id,
    pub incarnation: Id,
    /// The one protocol version the daemon speaks.
    pub version: Version,
    /// The WSS URL, ending `/rpc`.
    pub url: String,
    /// SHA-256 of the TLS certificate's `SubjectPublicKeyInfo` DER.
    pub spki_sha256: Digest,
}

/// The pin of a DER certificate: SHA-256 of its `SubjectPublicKeyInfo`.
pub fn pin(certificate: &[u8]) -> Option<Digest> {
    spki(certificate).map(Digest::of)
}

/// The `SubjectPublicKeyInfo` element of a DER X.509 certificate.
pub fn spki(certificate: &[u8]) -> Option<&[u8]> {
    let (_, certificate, _) = element(certificate)?;
    let (_, mut tbs, _) = element(certificate)?;
    // version [0] is optional; serial, signature, issuer, validity and
    // subject precede the key.
    if tbs.first() == Some(&0xa0) {
        tbs = element(tbs)?.2;
    }
    for _ in 0..5 {
        tbs = element(tbs)?.2;
    }
    let (whole, _, _) = element(tbs)?;
    (tbs.first() == Some(&0x30)).then_some(whole)
}

/// Splits one DER element off `bytes`: the whole element, its contents and
/// the rest.
fn element(bytes: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    let first = *bytes.get(1)?;
    let (length, header) = if first < 0x80 {
        (usize::from(first), 2)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > 4 {
            return None;
        }
        let length = bytes.get(2..2 + count)?.iter().fold(0usize, |n, &b| (n << 8) | usize::from(b));
        (length, 2 + count)
    };
    let end = header.checked_add(length)?;
    let whole = bytes.get(..end)?;
    Some((whole, &whole[header..], &bytes[end..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_and_long_lengths_and_truncation() {
        assert_eq!(element(&[0x30, 0x01, 0xff, 0x00]), Some((&[0x30, 0x01, 0xff][..], &[0xff][..], &[0x00][..])));
        let long = [&[0x30, 0x81, 0x80][..], &[0u8; 0x80]].concat();
        assert_eq!(element(&long).unwrap().1.len(), 0x80);
        assert_eq!(element(&[0x30, 0x05, 0x00]), None);
        assert_eq!(spki(&[0x30, 0x00]), None);
    }
}
