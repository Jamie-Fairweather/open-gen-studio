//! The one way to start a reqwest client.
//!
//! reqwest is built with `rustls-no-provider`, so it brings no TLS crypto of its own and
//! panics when a client is built before a rustls crypto provider is installed for the
//! process. Every client starts from [`blocking_builder`], which installs ring first.
//! `clippy.toml` refuses `Client::builder()`, `Client::new()` and `ClientBuilder::new()`
//! anywhere else.

use std::sync::Once;

/// A blocking reqwest client builder whose TLS is ready to use.
#[allow(clippy::disallowed_methods)] // The one place a client may be started from.
pub(crate) fn blocking_builder() -> reqwest::blocking::ClientBuilder {
    install_crypto_provider();
    reqwest::blocking::Client::builder()
}

/// Make ring the process's rustls crypto provider, once.
fn install_crypto_provider() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        // An error only means a provider is already installed, which serves just as well.
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_builds_with_tls_ready() {
        let client = blocking_builder().build();
        assert!(client.is_ok(), "{:?}", client.err());
        assert!(rustls::crypto::CryptoProvider::get_default().is_some());
    }

    #[test]
    fn building_again_reuses_the_installed_provider() {
        let first = blocking_builder().build();
        let second = blocking_builder().build();
        assert!(first.is_ok() && second.is_ok());
    }
}
