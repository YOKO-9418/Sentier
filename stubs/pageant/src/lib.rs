//! Stub de la crate `pageant` (client Pageant de russh).
//!
//! Le cahier des charges interdit Pageant. russh dépend sans condition de
//! cette crate sous Windows ; ce remplacement (via `[patch.crates-io]`) ne
//! contient aucun code Pageant : toute tentative échoue avec `NotFound`.
#![forbid(unsafe_code)]

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

#[derive(thiserror::Error, Debug)]
pub enum Error {
    #[error("Pageant non pris en charge")]
    NotFound,
    #[error(transparent)]
    IoError(#[from] io::Error),
}

/// Flux jamais constructible avec succès.
#[derive(Debug)]
pub struct PageantStream(());

impl PageantStream {
    pub async fn new() -> Result<Self, Error> {
        Err(Error::NotFound)
    }
}

fn unsupported() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "Pageant non pris en charge")
}

impl AsyncRead for PageantStream {
    fn poll_read(self: Pin<&mut Self>, _: &mut Context<'_>, _: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Err(unsupported()))
    }
}

impl AsyncWrite for PageantStream {
    fn poll_write(self: Pin<&mut Self>, _: &mut Context<'_>, _: &[u8]) -> Poll<io::Result<usize>> {
        Poll::Ready(Err(unsupported()))
    }
    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Err(unsupported()))
    }
    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}
