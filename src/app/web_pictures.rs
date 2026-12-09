use std::collections::HashMap;
use std::sync::Arc;

use gpui::{App, Global, Image};

use super::avatar_pictures::gpui_format;
use crate::image_facts;
use crate::viewer::{FetchedHostPicture, HostPicture, HostPicturePort, HostPictures};

/// The pictures of PR text for the whole app, so every window shares one fetch each.
pub struct WebPictures {
    pictures: HostPictures,
    shown: HashMap<String, ShownPicture>,
    port: Arc<dyn HostPicturePort>,
}

impl Global for WebPictures {}

#[derive(Clone)]
pub struct ShownPicture {
    pub image: Arc<Image>,
    pub width: u32,
    pub height: u32,
}

/// How the text draws a picture at a web address now.
pub enum WebPicture {
    Fetching,
    Shown(ShownPicture),
    Link,
}

impl WebPictures {
    pub fn install(port: Arc<dyn HostPicturePort>, cx: &mut App) {
        cx.set_global(Self {
            pictures: HostPictures::default(),
            shown: HashMap::new(),
            port,
        });
    }

    /// The picture at `url`; its fetch starts on the first ask.
    pub fn picture(url: &str, cx: &mut App) -> WebPicture {
        let Some(pictures) = cx.try_global::<Self>() else {
            return WebPicture::Link;
        };
        if let Some(shown) = pictures.shown.get(url) {
            return WebPicture::Shown(shown.clone());
        }
        let port = Arc::clone(&pictures.port);
        let (picture, fetch) = cx.global_mut::<Self>().pictures.want(url, port.as_ref());
        if let Some(fetch) = fetch {
            cx.spawn(async move |cx| {
                let fetched = cx
                    .background_executor()
                    .spawn(async move { fetch.run(port.as_ref()) })
                    .await;
                cx.update(|cx| {
                    cx.global_mut::<Self>().landed(fetched);
                    cx.refresh_windows();
                });
            })
            .detach();
        }
        match picture {
            HostPicture::Fetching => WebPicture::Fetching,
            HostPicture::Fetched(_) | HostPicture::Link => WebPicture::Link,
        }
    }

    fn landed(&mut self, fetched: FetchedHostPicture) {
        let url = fetched.url().to_owned();
        self.pictures.landed(fetched);
        let Some(bytes) = self.pictures.fetched(&url) else {
            return;
        };
        let (Some(format), Some(size)) = (gpui_format(bytes), image_facts::measure(&url, bytes))
        else {
            return;
        };
        let shown = ShownPicture {
            image: Arc::new(Image::from_bytes(format, bytes.to_vec())),
            width: size.width,
            height: size.height,
        };
        self.shown.insert(url, shown);
    }
}
