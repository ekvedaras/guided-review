//! The PR's conversation on GitHub: its issue comments and the text of its submitted reviews.

use anyhow::Context;
use serde::Deserialize;

use super::{GitHub, at, names, non_empty_id, pull_request_variables};
use crate::pull_request::PullRequestUrl;
use crate::viewer::{
    CommentId, Conversation, ConversationEntry, ConversationPort, EntryKind, HostError,
    ReactionCount, ReviewOutcome, ThreadComment,
};

/// GitHub lists at most 100 of each; a conversation longer than that shows its latest 100.
const CONVERSATION_QUERY: &str = "query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) { pullRequest(number: $number) {
    comments(last: 100) { nodes { id url body createdAt viewerDidAuthor
      reactionGroups { content viewerHasReacted reactors { totalCount } }
      author { login __typename avatarUrl(size: 64) } } }
    reviews(last: 100) { nodes { id url body state submittedAt viewerDidAuthor
      reactionGroups { content viewerHasReacted reactors { totalCount } }
      author { login __typename avatarUrl(size: 64) } } }
  } }
}";

impl ConversationPort for GitHub {
    fn conversation(&self, pr: &PullRequestUrl) -> Result<Conversation, HostError> {
        let data = self
            .graphql(
                CONVERSATION_QUERY,
                &pull_request_variables(pr, &serde_json::Value::Null),
            )
            .map_err(|error| {
                error.context(format!(
                    "could not read the conversation of {pr} from GitHub"
                ))
            })?;
        Ok(parse_conversation(&data)?)
    }

    fn comment_on_conversation(
        &self,
        pr: &PullRequestUrl,
        body: &str,
    ) -> Result<CommentId, HostError> {
        let subject_id = self.pull_request_id(pr)?;
        let data = self
            .graphql(
                "mutation($input: AddCommentInput!) {
                    addComment(input: $input) { commentEdge { node { id } } }
                }",
                &serde_json::json!({"input": {"subjectId": subject_id, "body": body}}),
            )
            .map_err(|error| error.context("could not post the comment"))?;
        Ok(non_empty_id(at(&data, "/addComment/commentEdge/node/id"))
            .map(|id| CommentId::new(&id))
            .context("GitHub did not say which comment it posted")?)
    }

    fn edit_conversation_entry(
        &self,
        comment_id: &CommentId,
        kind: EntryKind,
        body: &str,
    ) -> Result<(), HostError> {
        let (mutation, input) = match kind {
            EntryKind::Comment => (
                "mutation($input: UpdateIssueCommentInput!) {
                    updateIssueComment(input: $input) { issueComment { id } }
                }",
                serde_json::json!({"id": comment_id, "body": body}),
            ),
            EntryKind::Review(_) => (
                "mutation($input: UpdatePullRequestReviewInput!) {
                    updatePullRequestReview(input: $input) { pullRequestReview { id } }
                }",
                serde_json::json!({"pullRequestReviewId": comment_id, "body": body}),
            ),
        };
        self.graphql(mutation, &serde_json::json!({"input": input}))
            .map_err(|error| error.context("could not edit the comment"))?;
        Ok(())
    }

    fn delete_conversation_comment(&self, comment_id: &CommentId) -> Result<(), HostError> {
        self.graphql(
            "mutation($input: DeleteIssueCommentInput!) {
                deleteIssueComment(input: $input) { clientMutationId }
            }",
            &serde_json::json!({"input": {"id": comment_id}}),
        )
        .map_err(|error| error.context("could not delete the comment"))?;
        Ok(())
    }
}

/// What GitHub says of one comment, wherever it was written.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CommentJson {
    id: String,
    url: String,
    body: String,
    #[serde(default)]
    reaction_groups: Vec<ReactionGroupJson>,
    #[serde(default)]
    viewer_did_author: bool,
    /// GitHub answers `null` for a deleted account.
    author: Option<AuthorJson>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReactionGroupJson {
    content: String,
    viewer_has_reacted: bool,
    reactors: ReactorsJson,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReactorsJson {
    total_count: usize,
}

#[derive(Deserialize)]
struct AuthorJson {
    login: String,
    #[serde(default, rename = "avatarUrl")]
    avatar_url: String,
    #[serde(rename = "__typename")]
    kind: String,
}

impl CommentJson {
    /// A review sent with no text of its own says nothing in the conversation.
    fn says_something(&self) -> bool {
        !self.body.trim().is_empty()
    }

    pub(super) fn into_comment(self) -> ThreadComment {
        ThreadComment {
            avatar_url: self
                .author
                .as_ref()
                .map(|author| author.avatar_url.clone())
                .filter(|url| !url.is_empty()),
            is_bot: self
                .author
                .as_ref()
                .is_some_and(|author| author.kind == "Bot"),
            by_agent: None,
            author: self
                .author
                .map_or_else(|| "ghost".to_owned(), |author| author.login),
            id: CommentId::new(&self.id),
            by_viewer: self.viewer_did_author,
            body: self.body,
            url: self.url,
            reactions: self
                .reaction_groups
                .into_iter()
                .filter(|group| group.reactors.total_count > 0)
                .filter_map(|group| {
                    Some(ReactionCount {
                        reaction: names::reaction_named(&group.content)?,
                        count: group.reactors.total_count,
                        viewer_has_reacted: group.viewer_has_reacted,
                    })
                })
                .collect(),
        }
    }
}

/// Reviews with no text say nothing in the conversation, and a pending one is not sent yet.
pub(crate) fn parse_conversation(data: &serde_json::Value) -> anyhow::Result<Conversation> {
    #[derive(Deserialize)]
    struct Data {
        repository: Repository,
    }
    #[derive(Deserialize)]
    struct Repository {
        #[serde(rename = "pullRequest")]
        pull_request: PullRequest,
    }
    #[derive(Deserialize)]
    struct PullRequest {
        comments: Nodes<IssueCommentJson>,
        reviews: Nodes<ReviewJson>,
    }
    #[derive(Deserialize)]
    struct Nodes<T> {
        nodes: Vec<T>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct IssueCommentJson {
        created_at: String,
        #[serde(flatten)]
        comment: CommentJson,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct ReviewJson {
        state: String,
        submitted_at: Option<String>,
        #[serde(flatten)]
        comment: CommentJson,
    }

    let pull_request = serde_json::from_value::<Data>(data.clone())
        .context("GitHub answered the conversation query in a shape it never had")?
        .repository
        .pull_request;
    let comments = pull_request.comments.nodes.into_iter().map(|node| {
        (
            node.created_at,
            ConversationEntry {
                kind: EntryKind::Comment,
                comment: node.comment.into_comment(),
            },
        )
    });
    let reviews = pull_request.reviews.nodes.into_iter().filter_map(|node| {
        let outcome = match node.state.as_str() {
            "APPROVED" => ReviewOutcome::Approved,
            "CHANGES_REQUESTED" => ReviewOutcome::ChangesRequested,
            "COMMENTED" => ReviewOutcome::Commented,
            "DISMISSED" => ReviewOutcome::Dismissed,
            _ => return None,
        };
        if !node.comment.says_something() {
            return None;
        }
        Some((
            node.submitted_at?,
            ConversationEntry {
                kind: EntryKind::Review(outcome),
                comment: node.comment.into_comment(),
            },
        ))
    });
    let mut entries: Vec<(String, ConversationEntry)> = comments.chain(reviews).collect();
    entries.sort_by(|(written, _), (other, _)| written.cmp(other));
    Ok(Conversation::of(
        entries.into_iter().map(|(_, entry)| entry).collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, at: &str, body: &str) -> serde_json::Value {
        serde_json::json!({
            "id": id, "url": format!("https://github.com/acme/shop/pull/7#{id}"), "body": body,
            "createdAt": at, "submittedAt": at, "viewerDidAuthor": false, "reactionGroups": [],
            "author": {"login": "alice", "__typename": "User", "avatarUrl": ""},
        })
    }

    #[test]
    fn comments_and_review_texts_are_read_in_the_order_they_were_written() {
        let mut approved = node("PRR1", "2026-12-02T10:00:00Z", "Ship it.");
        approved["state"] = "APPROVED".into();
        let mut silent = node("PRR2", "2026-12-03T10:00:00Z", "");
        silent["state"] = "COMMENTED".into();
        let mut pending = node("PRR3", "2026-12-04T10:00:00Z", "Not sent.");
        pending["state"] = "PENDING".into();
        let data = serde_json::json!({"repository": {"pullRequest": {
            "comments": {"nodes": [node("IC2", "2026-12-05T10:00:00Z", "Thanks."), node("IC1", "2026-12-01T10:00:00Z", "Why cents?")]},
            "reviews": {"nodes": [approved, silent, pending]},
        }}});

        let conversation = parse_conversation(&data).unwrap();

        let read: Vec<(&str, EntryKind)> = conversation
            .entries()
            .iter()
            .map(|entry| (entry.comment.body.as_str(), entry.kind))
            .collect();
        assert_eq!(
            read,
            [
                ("Why cents?", EntryKind::Comment),
                ("Ship it.", EntryKind::Review(ReviewOutcome::Approved)),
                ("Thanks.", EntryKind::Comment),
            ]
        );
    }
}
