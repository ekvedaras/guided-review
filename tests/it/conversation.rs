use crate::support::app_path::AppPath;
use crate::support::fake_ports::{FakeHost, HostCall, SentLog};
use crate::support::{FixtureRepo, save_typing};
use guided_review::local_git::LocalGit;
use guided_review::pull_request::PullRequestUrl;
use guided_review::review_subject::ReviewSubject;
use guided_review::tour::GuidedTour;
use guided_review::viewer::{
    Audience, CommentId, CommentRefusal, Conversation, ConversationEntry, EntryKind, PageRow,
    Reaction, ReactionChange, Review, ReviewOutcome, ReviewStateFile, SendMode, TextBox,
    ThreadAction, ThreadActionResult, ThreadComment,
};
use serde_json::json;

const PR: &str = "https://github.com/acme/shop/pull/7";

struct Pull {
    repo: FixtureRepo,
    base: String,
    head: String,
    sent: SentLog,
}

impl Pull {
    fn new() -> Self {
        let repo = FixtureRepo::cloned_from("acme/shop");
        repo.write("cart.txt", "total\n");
        let base = repo.commit("base");
        repo.write("cart.txt", "total in cents\n");
        let head = repo.commit("head");
        Self {
            repo,
            base,
            head,
            sent: SentLog::default(),
        }
    }

    fn host_with(&self, conversation: Vec<ConversationEntry>) -> FakeHost {
        let mut host = FakeHost::with_pull("main-tip", &self.head, &self.sent);
        host.conversation = conversation;
        host
    }

    /// On the summary, which shows the conversation, with it read from `host`.
    fn open(&self, host: &FakeHost) -> Review {
        let tour: GuidedTour = serde_json::from_value(json!({
            "pr": PR,
            "base": self.base,
            "head": self.head,
            "title": "Cart",
            "summary": [],
            "steps": [{"id": "cart", "title": "Cart", "why": "because", "pieces": [{"file": "cart.txt"}], "children": []}],
        }))
        .unwrap();
        let source = LocalGit::find(&crate::support::shop_on_github(), self.repo.path())
            .unwrap()
            .unwrap();
        let pr: PullRequestUrl = PR.parse().unwrap();
        let state_file =
            ReviewStateFile::for_subject(&self.repo.folders(), &ReviewSubject::from(pr));
        let mut review = Review::open(
            tour,
            &source,
            state_file,
            crate::support::fake_ports::every_capability(),
        )
        .unwrap();
        review.pull_conversation(host).unwrap();
        review.go_to_summary();
        review
    }
}

fn said(id: &str, author: &str, body: &str) -> ThreadComment {
    ThreadComment {
        id: CommentId::new(id),
        author: author.into(),
        avatar_url: None,
        is_bot: false,
        by_agent: None,
        by_viewer: author == "me",
        body: body.into(),
        url: format!("{PR}#issuecomment-{id}"),
        reactions: Vec::new(),
    }
}

fn comment(id: &str, author: &str, body: &str) -> ConversationEntry {
    ConversationEntry {
        kind: EntryKind::Comment,
        comment: said(id, author, body),
    }
}

fn review_text(id: &str, author: &str, outcome: ReviewOutcome, body: &str) -> ConversationEntry {
    ConversationEntry {
        kind: EntryKind::Review(outcome),
        comment: said(id, author, body),
    }
}

/// The conversation's entries as the page shows them: who said what.
fn shown(review: &Review) -> Vec<(String, String)> {
    review
        .page()
        .rows()
        .iter()
        .filter_map(|row| match row {
            PageRow::ConversationEntry(row) => Some((
                row.entry.comment.author.clone(),
                row.entry.comment.body.clone(),
            )),
            _ => None,
        })
        .collect()
}

fn reply(mode: SendMode) -> ThreadAction {
    ThreadAction::Reply {
        thread_id: Conversation::thread_id(),
        mode,
        audience: Audience::Author,
    }
}

fn write_in_conversation(review: &mut Review, text: &str) {
    let text_box = TextBox::Reply(Conversation::thread_id());
    review.open_box(&text_box).unwrap();
    review.type_in(&text_box, text).unwrap();
}

#[test]
fn the_summary_shows_the_conversation_comments_and_review_texts_oldest_first() {
    let pull = Pull::new();
    let host = pull.host_with(vec![
        comment("IC1", "alice", "Why cents?"),
        review_text(
            "PRR1",
            "bob",
            ReviewOutcome::ChangesRequested,
            "Round it first.",
        ),
        comment("IC2", "carol", "Agreed."),
    ]);

    let review = pull.open(&host);

    assert_eq!(
        shown(&review),
        [
            ("alice", "Why cents?"),
            ("bob", "Round it first."),
            ("carol", "Agreed.")
        ]
        .map(|(who, what)| (who.to_owned(), what.to_owned()))
    );
}

#[test]
fn a_comment_in_the_conversation_is_posted_at_once_and_shows_there() {
    let pull = Pull::new();
    let host = pull.host_with(vec![comment("IC1", "alice", "Why cents?")]);
    let mut review = pull.open(&host);
    write_in_conversation(&mut review, "Fewer rounding errors.");
    save_typing(&mut review);

    let result = review.act_on_thread(reply(SendMode::CommentNow), &host);

    assert_eq!(result, ThreadActionResult::Done);
    assert!(
        pull.sent
            .host_calls()
            .contains(&HostCall::CommentOnConversation {
                body: "Fewer rounding errors.".to_owned()
            })
    );
    assert_eq!(
        shown(&review).last(),
        Some(&("me".to_owned(), "Fewer rounding errors.".to_owned()))
    );
    assert_eq!(
        review.text_of(&TextBox::Reply(Conversation::thread_id())),
        None
    );
}

#[test]
fn a_comment_in_the_conversation_never_joins_the_pending_review() {
    let pull = Pull::new();
    let host = pull.host_with(Vec::new());
    let mut review = pull.open(&host);
    write_in_conversation(&mut review, "Fewer rounding errors.");

    let result = review.act_on_thread(reply(SendMode::AddToReview), &host);

    assert_eq!(
        result,
        ThreadActionResult::Refused(CommentRefusal::NotOffered)
    );
    assert!(
        !pull
            .sent
            .host_calls()
            .iter()
            .any(|call| matches!(call, HostCall::CommentOnConversation { .. }))
    );
}

#[test]
fn an_edit_of_your_comment_or_review_text_tells_the_host_which_it_is() {
    let pull = Pull::new();
    let host = pull.host_with(vec![
        comment("IC1", "me", "Why cents?"),
        review_text("PRR1", "me", ReviewOutcome::Approved, "Fine by me."),
    ]);
    let mut review = pull.open(&host);

    for id in ["IC1", "PRR1"] {
        let text_box = TextBox::Edit(CommentId::new(id));
        review.open_box(&text_box).unwrap();
        review.type_in(&text_box, "Edited.").unwrap();
        let result = review.act_on_thread(
            ThreadAction::EditComment {
                comment_id: CommentId::new(id),
            },
            &host,
        );
        assert_eq!(result, ThreadActionResult::Done, "{id}");
    }

    let edits: Vec<_> = pull
        .sent
        .host_calls()
        .into_iter()
        .filter_map(|call| match call {
            HostCall::EditConversationEntry {
                comment_id, kind, ..
            } => Some((comment_id.to_string(), kind)),
            _ => None,
        })
        .collect();
    assert_eq!(
        edits,
        [
            ("IC1".to_owned(), EntryKind::Comment),
            (
                "PRR1".to_owned(),
                EntryKind::Review(ReviewOutcome::Approved)
            )
        ]
    );
    assert_eq!(
        shown(&review),
        [("me", "Edited."), ("me", "Edited.")].map(|(who, what)| (who.to_owned(), what.to_owned()))
    );
}

#[test]
fn your_comment_goes_once_you_say_yes_but_a_review_text_stays_with_its_review() {
    let pull = Pull::new();
    let host = pull.host_with(vec![
        comment("IC1", "me", "Why cents?"),
        review_text("PRR1", "me", ReviewOutcome::Approved, "Fine by me."),
    ]);
    let mut review = pull.open(&host);
    let delete = |id: &str| ThreadAction::DeleteComment {
        comment_id: CommentId::new(id),
    };

    review.ask_to_delete(&CommentId::new("IC1"));
    let comment_deleted = review.act_on_thread(delete("IC1"), &host);
    review.ask_to_delete(&CommentId::new("PRR1"));
    let review_text_deleted = review.act_on_thread(delete("PRR1"), &host);

    assert_eq!(comment_deleted, ThreadActionResult::Done);
    assert_eq!(
        review_text_deleted,
        ThreadActionResult::Refused(CommentRefusal::NotOffered)
    );
    assert_eq!(
        shown(&review),
        [("me".to_owned(), "Fine by me.".to_owned())]
    );
}

#[test]
fn a_reaction_in_the_conversation_shows_once_the_host_has_it() {
    let pull = Pull::new();
    let host = pull.host_with(vec![comment("IC1", "alice", "Why cents?")]);
    let mut review = pull.open(&host);

    let result = review.act_on_thread(
        ThreadAction::SetReaction {
            comment_id: CommentId::new("IC1"),
            reaction: Reaction::Heart,
            change: ReactionChange::Add,
        },
        &host,
    );

    assert_eq!(result, ThreadActionResult::Done);
    let hearts = review.conversation().unwrap().entries()[0]
        .comment
        .reactions
        .clone();
    assert_eq!(hearts.len(), 1);
    assert!(hearts[0].viewer_has_reacted);
}
