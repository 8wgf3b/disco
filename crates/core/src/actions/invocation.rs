use super::spec::Origin;
use super::spec::{Action, DiscordPresentation};
use crate::{AppError, CreateMessage};
use serde::Deserialize;
use tokio::sync::oneshot;
use tracing::warn;

pub struct Invocation {
    pub action: &'static str,
    pub args: serde_json::Value,
    pub origin: Origin,
    responder: oneshot::Sender<Result<CreateMessage, AppError>>,
}

impl Invocation {
    pub(crate) fn new(
        action: &'static str,
        args: serde_json::Value,
        origin: Origin,
        responder: oneshot::Sender<Result<CreateMessage, AppError>>,
    ) -> Self {
        Self {
            action,
            args,
            origin,
            responder,
        }
    }

    pub fn accept<A: Action>(self) -> Option<Request<A>> {
        if self.action != A::NAME {
            None
        } else {
            let args = match A::Args::deserialize(&self.args) {
                Ok(args) => args,
                Err(e) => {
                    let _ = self
                        .responder
                        .send(Err(AppError::InvalidArgs(e.to_string())));
                    return None;
                }
            };
            Some(Request {
                args,
                origin: self.origin,
                responder: Responder::new(self.responder),
            })
        }
    }
}

#[must_use]
pub struct Responder {
    sender: Option<oneshot::Sender<Result<CreateMessage, AppError>>>,
}

impl Responder {
    pub fn new(sender: oneshot::Sender<Result<CreateMessage, AppError>>) -> Self {
        Self {
            sender: Some(sender),
        }
    }

    /// Deliver the response to the caller (consumes self so it can't be answered twice)
    pub fn respond(mut self, result: Result<CreateMessage, AppError>) {
        if let Some(sender) = self.sender.take() {
            let _ = sender.send(result);
        }
    }
}

impl Drop for Responder {
    fn drop(&mut self) {
        if self.sender.is_some() {
            warn!("Responder dropped without answering invocation");
        }
    }
}

pub struct Request<A: Action> {
    pub args: A::Args,
    pub origin: Origin,
    responder: Responder,
}

impl<A: Action> Request<A> {
    pub(crate) fn new(args: A::Args, origin: Origin, responder: Responder) -> Self {
        Self {
            args,
            origin,
            responder,
        }
    }

    pub fn respond(self, result: Result<A::Output, AppError>) {
        let msg_result = result.map(|output| output.to_discord());
        self.responder.respond(msg_result);
    }
}
