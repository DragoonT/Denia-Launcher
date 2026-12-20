//! Template stub: the public template does not call any game API.
//! The main view keeps its built-in banners and entries.

pub struct Content {
    pub banners: Vec<Banner>,
    pub posts: Vec<Post>,
}
pub struct Banner {
    pub image: Image,
}
pub struct Image {
    pub url: String,
    pub link: String,
}
pub struct Post {
    pub kind: String,
    pub title: String,
    pub link: String,
    pub date: String,
}

pub fn tab_of(_kind: &str) -> Option<usize> {
    None
}
pub fn cached() -> Option<Content> {
    None
}
pub fn fetch() -> Result<Content, String> {
    Err("offline".into())
}
pub fn image(_url: &str, _online: bool) -> Option<Vec<u8>> {
    None
}

/// Where the View Events button goes.
pub fn cached_events_link() -> String {
    "https://github.com/DragoonT".into()
}
pub fn fetch_events_link() -> Option<String> {
    None
}
