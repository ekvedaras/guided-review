//! Pictures that a PR's text shows from its code host's own store, as GitHub keeps the screenshots
//! pasted into a description. The host gives a private repo's pictures only to a signed-in reader,
//! so they are fetched through the host's adapter. A picture from anywhere else stays a link: the
//! app loads nothing that a stranger's text points it at.

use std::collections::HashMap;
use std::sync::Arc;

/// The code hosts' picture stores.
pub trait HostPicturePort: Send + Sync {
    /// True when `url` is in a code host's picture store.
    fn stores(&self, url: &str) -> bool;
    fn picture(&self, url: &str) -> anyhow::Result<Vec<u8>>;
}

/// What the text shows for a picture's address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostPicture {
    /// Room kept for it while it is fetched.
    Fetching,
    Fetched(Arc<[u8]>),
    /// Not in a host's store, or the fetch failed: the alt text links to it, as before.
    Link,
}

/// The fetched pictures of the whole app run, each fetched once.
#[derive(Debug, Default)]
pub struct HostPictures {
    by_url: HashMap<String, HostPicture>,
}

impl HostPictures {
    /// What to show for `url` now, with the fetch to start on its first ask.
    pub fn want(
        &mut self,
        url: &str,
        port: &dyn HostPicturePort,
    ) -> (HostPicture, Option<HostPictureFetch>) {
        if let Some(known) = self.by_url.get(url) {
            return (known.clone(), None);
        }
        if !port.stores(url) {
            self.by_url.insert(url.to_owned(), HostPicture::Link);
            return (HostPicture::Link, None);
        }
        self.by_url.insert(url.to_owned(), HostPicture::Fetching);
        let fetch = HostPictureFetch {
            url: url.to_owned(),
        };
        (HostPicture::Fetching, Some(fetch))
    }

    /// The picture's bytes, once fetched.
    pub fn fetched(&self, url: &str) -> Option<&Arc<[u8]>> {
        match self.by_url.get(url)? {
            HostPicture::Fetched(bytes) => Some(bytes),
            HostPicture::Fetching | HostPicture::Link => None,
        }
    }

    pub fn landed(&mut self, fetched: FetchedHostPicture) {
        let picture = match fetched.bytes {
            Some(bytes) => HostPicture::Fetched(bytes.into()),
            None => HostPicture::Link,
        };
        self.by_url.insert(fetched.url, picture);
    }
}

/// One fetch, owned so it can run off the UI thread.
pub struct HostPictureFetch {
    url: String,
}

impl HostPictureFetch {
    pub fn run(self, port: &dyn HostPicturePort) -> FetchedHostPicture {
        FetchedHostPicture {
            bytes: port.picture(&self.url).ok(),
            url: self.url,
        }
    }
}

pub struct FetchedHostPicture {
    url: String,
    bytes: Option<Vec<u8>>,
}

impl FetchedHostPicture {
    pub fn url(&self) -> &str {
        &self.url
    }
}
