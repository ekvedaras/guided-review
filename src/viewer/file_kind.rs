//! What kind of file a changed file is, by its path, so the trees can draw one icon per kind.

use crate::file_path::FilePath;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Code,
    Markdown,
    Config,
    Lock,
    Image,
    Test,
    Other,
}

const CODE: [&str; 24] = [
    "php", "ts", "tsx", "js", "jsx", "mjs", "cjs", "rs", "py", "go", "rb", "java", "kt", "swift",
    "c", "h", "cpp", "cs", "sh", "css", "scss", "html", "vue", "blade",
];
const CONFIG: [&str; 7] = ["json", "yml", "yaml", "toml", "ini", "env", "xml"];
const IMAGE: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "svg", "ico"];
const TEST_FOLDERS: [&str; 3] = ["tests", "test", "__tests__"];

impl FileKind {
    /// A lock file and a test file are told first, since their extensions say code or config.
    pub fn of(path: &FilePath) -> Self {
        let (folders, name) = path
            .as_str()
            .rsplit_once('/')
            .unwrap_or(("", path.as_str()));
        let (stem, extension) = name
            .rsplit_once('.')
            .map_or((name, ""), |(stem, extension)| (stem, extension));
        let extension = extension.to_lowercase();
        let lowercase_name = name.to_lowercase();
        if extension == "lock" || lowercase_name.ends_with("-lock.json") {
            Self::Lock
        } else if folders
            .split('/')
            .any(|folder| TEST_FOLDERS.contains(&folder))
            || lowercase_name.contains(".test.")
            || lowercase_name.contains(".spec.")
            || stem.ends_with("_test")
            || stem.ends_with("Test")
        {
            Self::Test
        } else if extension == "md" || extension == "mdx" {
            Self::Markdown
        } else if IMAGE.contains(&extension.as_str()) {
            Self::Image
        } else if CONFIG.contains(&extension.as_str()) {
            Self::Config
        } else if CODE.contains(&extension.as_str()) {
            Self::Code
        } else {
            Self::Other
        }
    }
}
