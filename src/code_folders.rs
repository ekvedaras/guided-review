//! Where the reviewer keeps their code, to find a clone nobody named and to suggest a place for a new one.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::pull_request::HostedRepo;

/// Folders in home where people keep their code, the usual first.
const CODE_FOLDERS: &[&str] = &[
    "Work",
    "Code",
    "code",
    "Projects",
    "projects",
    "Developer",
    "dev",
    "src",
    "repos",
    "git",
    "PhpStormProjects",
    "IdeaProjects",
    "WebstormProjects",
    "PycharmProjects",
    "GolandProjects",
    "RustroverProjects",
];

/// Best first for `repo`: the folders the config's clones lie in, those with most clones of the same
/// owner before the others, then the usual folders of home that exist.
pub fn code_folders(config: &Config, home: &Path, repo: &HostedRepo) -> Vec<PathBuf> {
    struct Beside {
        folder: PathBuf,
        of_same_owner: usize,
        clones: usize,
    }
    let mut beside: Vec<Beside> = Vec::new();
    for (clone, path) in config.clones_in(home) {
        let Some(folder) = path.parent().map(Path::to_path_buf) else {
            continue;
        };
        let of_same_owner = usize::from(
            clone.host == repo.host
                && clone
                    .repo
                    .namespace()
                    .eq_ignore_ascii_case(repo.repo.namespace()),
        );
        match beside.iter_mut().find(|known| known.folder == folder) {
            Some(known) => {
                known.clones += 1;
                known.of_same_owner += of_same_owner;
            }
            None => beside.push(Beside {
                folder,
                of_same_owner,
                clones: 1,
            }),
        }
    }
    beside.sort_by_key(|known| Reverse((known.of_same_owner, known.clones)));
    let usual = CODE_FOLDERS
        .iter()
        .map(|name| home.join(name))
        .filter(|folder| folder.is_dir());
    beside
        .into_iter()
        .map(|known| known.folder)
        .chain(usual)
        .collect()
}
