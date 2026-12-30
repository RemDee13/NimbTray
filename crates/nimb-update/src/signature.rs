//! Our signature under every file of an update, in the format of minisign.

use std::io::Read;

use minisign_verify::{PublicKey, Signature};

use crate::Problem;

/// Reads `file` to its end and compares it with the signature. One of the keys has to fit.
pub(crate) fn check(keys: &[String], signature: &str, file: &mut dyn Read) -> Result<(), Problem> {
    let mut contents = Vec::new();
    file.read_to_end(&mut contents).map_err(|_| Problem::NotVerified)?;
    let signature = Signature::decode(signature).map_err(|error| {
        nimb_core::log_error!("the signature of the update cannot be read: {error}");
        Problem::NotVerified
    })?;
    // The last argument refuses the old form of signatures, which we never use.
    let fits = keys
        .iter()
        .filter_map(|key| PublicKey::from_base64(key).ok())
        .any(|key| key.verify(&contents, &signature, false).is_ok());
    if fits {
        Ok(())
    } else {
        nimb_core::log_error!("the signature of the update is not ours");
        Err(Problem::NotVerified)
    }
}

#[cfg(test)]
pub(crate) fn is_key(key: &str) -> bool {
    PublicKey::from_base64(key).is_ok()
}
