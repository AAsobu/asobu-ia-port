//! A yes given in the chat, for apps that turn it on with `Options::yes_in_chat`. `mcp.rs` sends the
//! question and receives the answer, and `Gate::request` in `requests.rs` uses it. All of this stays in the
//! memory of one conversation: if it were written down, another program could use somebody else's yes.

use crate::{Answer, Fail, Options, Request, requests, util};
use serde_json::{Map, Value, json};
use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};

/// Where the answer comes: a box, and only a tick in it is a yes.
const QUESTION: &str = "permission";
const FIELD: &str = "answer";
/// Longer than this, a program could cut what the person has to read.
const LETTERS: usize = 3000;
/// Questions without an answer yet, and refusals. Past this the oldest go, and it is asked again.
const KEEP: usize = 50;
/// How long after its time a question can still get a no.
const LATE: Duration = Duration::from_secs(3600);

/// Exactly what was asked. Kept only in memory, with everything that a yes is tied to.
/// It holds secrets, so it cannot be printed.
#[derive(Clone, PartialEq)]
struct Question {
    action: String,
    /// With the secret ones.
    args: Map<String, Value>,
    request: Request,
}
/// A question that was sent, by the text that identifies it.
struct Sent {
    id: String,
    at: Instant,
    /// The call that has to come back.
    name: String,
    args: Map<String, Value>,
    question: Question,
    /// What this same call already has a yes for, and since when, if it asks more than once.
    yes: Vec<(Question, Instant)>,
}

/// What one conversation has asked in the chat. It is never written down: no other process, call or
/// conversation can use an answer.
#[derive(Default)]
pub(crate) struct Chat {
    sent: Vec<Sent>,
    refused: Vec<(Question, Instant)>,
}
/// What the person did with the question, for the call that comes back.
#[derive(Clone, Copy, PartialEq)]
enum Said {
    /// Nothing that counts: it is asked.
    Nothing,
    No,
    /// Closed, or sent without a tick.
    Silence,
}
/// One call that can ask in the chat.
pub(crate) struct Asking {
    /// Whether that program says that it can ask.
    able: bool,
    said: Said,
    yes: Vec<(Question, Instant)>,
    /// The ones of `yes` that the call has needed. Only these go on to its next question.
    used: RefCell<Vec<(Question, Instant)>>,
    refused: Vec<Question>,
    question: RefCell<Option<(Question, String)>>,
}

/// Whether the program says, in this message, that it can show a form to the person.
pub(crate) fn able(capabilities: Option<&Value>) -> bool {
    let form = capabilities.and_then(|c| c.get("elicitation"));
    // Empty means only forms.
    form.and_then(Value::as_object)
        .is_some_and(|m| m.is_empty() || m.get("form").is_some_and(Value::is_object))
}

impl Chat {
    /// Starts a call. An answer counts only if this conversation asked, the call is the same one and
    /// it is still in time; a no counts also later. Each question is good for one answer, whatever it is.
    pub fn call(
        &mut self,
        able: bool,
        lasts: Duration,
        name: &str,
        args: &Map<String, Value>,
        params: &Map<String, Value>,
    ) -> Asking {
        let id = params.get("requestState").and_then(Value::as_str);
        let sent = self.sent.iter().position(|s| Some(&*s.id) == id);
        let sent = sent.map(|p| self.sent.remove(p));
        // For a while more, for a no that comes late. Not for ever: what was asked can have secrets.
        let late = lasts.saturating_add(LATE);
        self.sent.retain(|s| s.at.elapsed() <= late);
        self.refused.retain(|r| r.1.elapsed() <= lasts);
        let mut asking = Asking {
            able,
            said: Said::Nothing,
            yes: Vec::new(),
            used: RefCell::default(),
            refused: Vec::new(),
            question: RefCell::default(),
        };
        if let Some(sent) = sent
            && able
            && sent.name == name
            && sent.args == *args
        {
            let answer = params.get("inputResponses").and_then(|r| r.get(QUESTION));
            let action = answer.and_then(|a| a.get("action"));
            let ticked =
                answer.and_then(|a| a.get("content")?.get(FIELD)) == Some(&Value::Bool(true));
            asking.yes = sent.yes;
            asking.yes.retain(|y| y.1.elapsed() <= lasts);
            match action.and_then(Value::as_str) {
                Some("accept") if ticked => {
                    if sent.at.elapsed() <= lasts {
                        asking.yes.push((sent.question, Instant::now()));
                    }
                }
                Some("decline") => {
                    self.refused.push((sent.question, Instant::now()));
                    asking.said = Said::No;
                }
                // Without a tick it is not a no either: that would stop the question for a while, and the
                // person would not know.
                Some("accept" | "cancel") => asking.said = Said::Silence,
                _ => {}
            }
        }
        asking.refused = self.refused.iter().map(|r| r.0.clone()).collect();
        asking
    }

    /// If the call failed after asking the person, what to send so that they are asked.
    pub fn ask(
        &mut self,
        asking: Asking,
        name: &str,
        args: Map<String, Value>,
        error: Option<&Fail>,
    ) -> Option<Value> {
        let (question, message) = asking.question.into_inner()?;
        // If it went well, the app did something else instead and there is nothing to ask. If not, its
        // code can be any: an action can look at the answer by itself.
        error?;
        let id = util::random_id();
        self.sent.push(Sent {
            id: id.clone(),
            at: Instant::now(),
            name: name.into(),
            args,
            question,
            yes: asking.used.into_inner(),
        });
        // A client that never answers.
        let old = self.sent.len().saturating_sub(KEEP);
        self.sent.drain(..old);
        let old = self.refused.len().saturating_sub(KEEP);
        self.refused.drain(..old);
        let schema = json!({
            "type": "object",
            // Without a default: accepting the form as it comes is not a yes.
            "properties": {FIELD: {
                "type": "boolean",
                "title": "Yes, do it once",
                "description": "Without a tick, nothing is done.",
            }},
        });
        Some(json!({
            "resultType": "input_required",
            "inputRequests": {QUESTION: {
                "method": "elicitation/create",
                "params": {"mode": "form", "message": message, "requestedSchema": schema},
            }},
            "requestState": id,
        }))
    }
}

impl Asking {
    /// Called with no window open.
    #[allow(clippy::too_many_arguments)]
    pub fn request(
        &self,
        app: &str,
        action: &str,
        args: &Map<String, Value>,
        shown: &Map<String, Value>,
        reason: &str,
        q: Request,
        options: &Options,
        allowed: &Cell<bool>,
    ) -> Result<Answer, Fail> {
        let cannot = |m: &str| Err(Fail::new("cannot_ask", m));
        if !self.able {
            return cannot(
                "Nothing was done. Only the person can allow this, and this program cannot ask them in the chat. If the app has a window or a console, they can open it and allow it there.",
            );
        }
        // Some programs show it all in one paragraph: who asks goes first, and what the assistant says,
        // last and quoted.
        let mut message = format!(
            "The app `{app}` asks before doing `{action}`: {}",
            requests::text(&q.summary, &q.details, &q.says, shown)
        );
        let reason = util::clip(reason, options.max_reason);
        if !reason.is_empty() {
            let reason = util::visible(&Value::from(reason).to_string());
            message += &format!("\nThe assistant says: {reason}");
        }
        let question = Question {
            action: action.into(),
            args: args.clone(),
            request: q,
        };
        if self.refused.contains(&question) {
            return Ok(Answer::Rejected);
        }
        if let Some(yes) = self.yes.iter().find(|y| y.0 == question) {
            let mut used = self.used.borrow_mut();
            if !used.contains(yes) {
                used.push(yes.clone());
            }
            allowed.set(true);
            return Ok(Answer::Accepted);
        }
        match self.said {
            Said::Nothing => {}
            Said::No => return Ok(Answer::Rejected),
            Said::Silence => {
                return Err(Fail::new(
                    "not_answered",
                    "Nothing was done. The person closed the question, did not answer in time or sent it without a tick. Do not repeat it by yourself: ask them first.",
                ));
            }
        }
        if message.chars().count() > LETTERS {
            return cannot(
                "Nothing was done. What the person has to read is too long for a question in the chat. Ask for less at a time, or have them open the app if it has a window or a console.",
            );
        }
        self.question
            .borrow_mut()
            .get_or_insert((question, message));
        Ok(Answer::Pending)
    }
}
