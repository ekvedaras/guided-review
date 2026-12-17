//! The PR's conversation: what was said about the PR as a whole, not on its lines. Its comments, and
//! the text a reviewer sent with a review, in the order they were written.

use super::pr_reviewers::ReviewOutcome;
use super::review_thread::{CommentId, ReviewThread, ThreadComment, ThreadId};

/// What the host knows of one thing said in the conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Comment,
    /// The text a reviewer sent with a review; the host keeps it with the review, so it can be
    /// edited but not deleted.
    Review(ReviewOutcome),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationEntry {
    pub kind: EntryKind,
    pub comment: ThreadComment,
}

impl ConversationEntry {
    pub fn can_be_deleted(&self) -> bool {
        self.kind == EntryKind::Comment && self.comment.by_viewer
    }
}

/// One entry as the page shows it, with what the reviewer has begun on it.
#[derive(Debug, Clone)]
pub struct EntryView {
    pub entry: ConversationEntry,
    /// The new text of the reviewer's own entry, while they edit it.
    pub edit_draft: Option<String>,
    pub delete_asked: bool,
}

/// The conversation as the host has it, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Conversation {
    entries: Vec<ConversationEntry>,
}

/// The id the conversation goes by among threads, so a reply to it is a reply like any other.
const THREAD_ID: &str = "pr-conversation";

impl Conversation {
    pub fn of(entries: Vec<ConversationEntry>) -> Self {
        Self { entries }
    }

    pub fn entries(&self) -> &[ConversationEntry] {
        &self.entries
    }

    pub fn thread_id() -> ThreadId {
        ThreadId::new(THREAD_ID)
    }

    pub fn is_thread(thread_id: &ThreadId) -> bool {
        thread_id.as_str() == THREAD_ID
    }

    pub fn entry(&self, comment_id: &CommentId) -> Option<&ConversationEntry> {
        self.entries
            .iter()
            .find(|entry| entry.comment.id == *comment_id)
    }

    fn comments(&self) -> impl Iterator<Item = &ThreadComment> {
        self.entries.iter().map(|entry| &entry.comment)
    }
}

/// Every comment the reviewer can act on: in the threads and in the conversation.
pub(super) fn known_comments<'a>(
    threads: &'a [ReviewThread],
    conversation: Option<&'a Conversation>,
) -> Vec<&'a ThreadComment> {
    threads
        .iter()
        .flat_map(|thread| &thread.comments)
        .chain(conversation.into_iter().flat_map(Conversation::comments))
        .collect()
}
