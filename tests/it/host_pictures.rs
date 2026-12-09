//! Pictures a PR's text shows from its code host's store: fetched once each through the host, and
//! links where the host keeps no such picture or the fetch fails.

use std::sync::Mutex;

use guided_review::github_web::{PictureAccess, picture_access};
use guided_review::viewer::{HostPicture, HostPicturePort, HostPictures};

const STORED: &str = "https://pictures.test/acme/shop/chart.png";

#[derive(Default)]
struct FakePictureStore {
    fails: bool,
    fetched: Mutex<Vec<String>>,
}

impl HostPicturePort for FakePictureStore {
    fn stores(&self, url: &str) -> bool {
        url.starts_with("https://pictures.test/")
    }

    fn picture(&self, url: &str) -> anyhow::Result<Vec<u8>> {
        self.fetched.lock().unwrap().push(url.to_owned());
        if self.fails {
            anyhow::bail!("the store did not answer");
        }
        Ok(vec![1, 2, 3])
    }
}

#[test]
fn a_stored_picture_is_fetched_once_and_then_shown() {
    let store = FakePictureStore::default();
    let mut pictures = HostPictures::default();

    let (first, fetch) = pictures.want(STORED, &store);
    assert_eq!(first, HostPicture::Fetching);
    pictures.landed(fetch.unwrap().run(&store));
    let (again, no_fetch) = pictures.want(STORED, &store);

    assert_eq!(again, HostPicture::Fetched(vec![1, 2, 3].into()));
    assert!(no_fetch.is_none());
    assert_eq!(store.fetched.lock().unwrap().len(), 1);
}

#[test]
fn a_picture_no_host_keeps_stays_a_link_and_is_never_fetched() {
    let store = FakePictureStore::default();
    let mut pictures = HostPictures::default();

    let (picture, fetch) = pictures.want("https://tracker.test/pixel.gif", &store);

    assert_eq!(picture, HostPicture::Link);
    assert!(fetch.is_none());
    assert!(store.fetched.lock().unwrap().is_empty());
}

#[test]
fn a_failed_fetch_leaves_a_link() {
    let store = FakePictureStore {
        fails: true,
        ..FakePictureStore::default()
    };
    let mut pictures = HostPictures::default();

    let (_, fetch) = pictures.want(STORED, &store);
    pictures.landed(fetch.unwrap().run(&store));

    assert_eq!(pictures.want(STORED, &store).0, HostPicture::Link);
}

#[test]
fn github_keeps_pasted_pictures_behind_the_readers_token_and_older_ones_open() {
    assert_eq!(
        picture_access(
            "https://github.com/user-attachments/assets/0f1e2d3c-4b5a-6978-8a9b-acbdcedf0123"
        ),
        Some(PictureAccess::SignedIn)
    );
    assert_eq!(
        picture_access("https://github.com/acme/shop/assets/123/0f1e2d3c-4b5a"),
        Some(PictureAccess::SignedIn)
    );
    assert_eq!(
        picture_access("https://user-images.githubusercontent.com/123/cart.png"),
        Some(PictureAccess::Open)
    );
    assert_eq!(
        picture_access("https://private-user-images.githubusercontent.com/123/cart.png?jwt=abc"),
        Some(PictureAccess::Open)
    );
    assert_eq!(picture_access("https://github.com/acme/shop/pull/7"), None);
    assert_eq!(picture_access("https://img.test/cart.png"), None);
}
