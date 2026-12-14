use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};

use crate::{ActionSpec, AppError, CreateMessage, Origin};

use super::Invocation;

use std::marker::PhantomData;

pub struct Open;
pub struct Frozen;

#[derive(Clone)]
pub struct ActionHandle {
    spec: Arc<ActionSpec>,
    tx: mpsc::Sender<Invocation>,
}

impl ActionHandle {
    pub fn spec(&self) -> &ActionSpec {
        &self.spec
    }

    pub async fn call(
        &self,
        origin: Origin,
        args: serde_json::Value,
    ) -> Result<CreateMessage, AppError> {
        (self.spec.validate)(&args)?;
        let (tx, rx) = oneshot::channel();
        let inv = Invocation::new(self.spec.name, args, origin, tx);
        self.tx
            .send(inv)
            .await
            .map_err(|_| AppError::ActionInboxClosed)?;
        rx.await.map_err(|_| AppError::ActionDropped)?
    }
}

pub struct ActionRouter<State = Open> {
    by_name: HashMap<&'static str, ActionHandle>,
    by_command: HashMap<&'static str, ActionHandle>,
    _state: PhantomData<State>,
}

impl Default for ActionRouter<Open> {
    fn default() -> Self {
        Self::new()
    }
}

impl ActionRouter<Open> {
    pub fn new() -> Self {
        Self {
            by_command: HashMap::new(),
            by_name: HashMap::new(),
            _state: PhantomData,
        }
    }

    /// Register one feature: all of its action specs + the sender to its single inbox.
    ///
    /// Each spec becomes an `ActionHandle` (an `Arc`'d spec + a clone of the inbox sender),
    /// indexed by both its action name and its slash-command alias.
    ///
    /// Fails at startup on any duplicate action name or duplicate command alias —
    /// whether the duplicate is inside this call or against an earlier one.
    pub fn register(
        &mut self,
        specs: Vec<ActionSpec>,
        tx: mpsc::Sender<Invocation>,
    ) -> Result<(), AppError> {
        for spec in specs {
            let handle = ActionHandle {
                spec: Arc::new(spec),
                tx: tx.clone(),
            };

            if self.by_name.contains_key(handle.spec().name) {
                return Err(AppError::DuplicateAction(handle.spec().name.to_string()));
            }
            if self.by_command.contains_key(handle.spec().command) {
                return Err(AppError::DuplicateCommand(
                    handle.spec().command.to_string(),
                ));
            }

            self.by_name.insert(handle.spec().name, handle.clone());
            self.by_command.insert(handle.spec().command, handle);
        }
        Ok(())
    }
}

impl ActionRouter<Open> {
    /// Freeze the router: no more registration is possible.
    ///
    /// Consumes the builder and returns the read-only router used by the
    /// Discord layer to resolve commands. This is the compile-time "no late
    /// registration" guarantee — after `build()`, `register` doesn't exist.
    pub fn build(self) -> ActionRouter<Frozen> {
        ActionRouter {
            by_name: self.by_name,
            by_command: self.by_command,
            _state: PhantomData,
        }
    }
}

impl ActionRouter<Frozen> {
    /// Resolve an action by its registered name (e.g. for scheduler/HTTP callers).
    pub fn resolve(&self, name: &str) -> Option<&ActionHandle> {
        self.by_name.get(name)
    }

    /// Resolve an action by its slash-command alias (e.g. for Discord interactions).
    pub fn resolve_command(&self, command: &str) -> Option<&ActionHandle> {
        self.by_command.get(command)
    }

    /// Iterate over every registered handle (e.g. to build the slash-command list).
    pub fn handles(&self) -> impl Iterator<Item = &ActionHandle> {
        self.by_name.values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;
    use serde_json::json;
    use serenity::all::UserId;

    #[derive(Deserialize, JsonSchema)]
    #[allow(dead_code)]
    struct PingArgs {
        count: u32,
    }

    struct Ping;
    impl Action for Ping {
        const NAME: &'static str = "test.ping";
        const COMMAND: &'static str = "ping";
        const HELP: &'static str = "ping help";
        type Args = PingArgs;
        type Output = String;
    }

    struct DupName;
    impl Action for DupName {
        const NAME: &'static str = "test.ping"; // same NAME as Ping
        const COMMAND: &'static str = "dup-name-cmd";
        const HELP: &'static str = "dup name";
        type Args = PingArgs;
        type Output = String;
    }

    struct DupCommand;
    impl Action for DupCommand {
        const NAME: &'static str = "test.dup-command";
        const COMMAND: &'static str = "ping"; // same COMMAND as Ping
        const HELP: &'static str = "dup command";
        type Args = PingArgs;
        type Output = String;
    }

    fn test_origin() -> Origin {
        Origin::Command {
            user: UserId::new(1),
        }
    }

    fn valid_args() -> serde_json::Value {
        json!({ "count": 3 })
    }

    fn one_action_router() -> (ActionRouter<Frozen>, mpsc::Receiver<Invocation>) {
        let (tx, rx) = mpsc::channel(8);
        let mut router = ActionRouter::new();
        router.register(vec![ActionSpec::of::<Ping>()], tx).unwrap();
        (router.build(), rx)
    }

    /// Spawn a fake actor: accepts the invocation as `Ping` and replies.
    async fn fake_ping_actor(mut rx: mpsc::Receiver<Invocation>) {
        while let Some(inv) = rx.recv().await {
            if let Some(req) = inv.accept::<Ping>() {
                let out = format!("pong x{}", req.args.count);
                req.respond(Ok(out));
            }
        }
    }

    #[tokio::test]
    async fn call_end_to_end() {
        let (router, rx) = one_action_router();
        tokio::spawn(fake_ping_actor(rx));

        let handle = router.resolve("test.ping").unwrap();
        // Serenity's CreateMessage fields are private (builder-only), so the seam
        // check is simply that the actor's reply made it back as Ok(CreateMessage).
        let _msg = handle.call(test_origin(), valid_args()).await.unwrap();
    }

    #[tokio::test]
    async fn args_rejected_before_queueing() {
        let (router, mut rx) = one_action_router();

        let handle = router.resolve("test.ping").unwrap();
        let err = handle
            .call(test_origin(), json!({ "count": "nope" }))
            .await
            .unwrap_err();

        assert!(matches!(err, AppError::InvalidArgs(_)));
        // Nothing was sent to the actor's inbox.
        assert!(matches!(
            rx.try_recv(),
            Err(mpsc::error::TryRecvError::Empty)
        ));
    }

    #[test]
    fn resolve_known_and_unknown() {
        let (router, _rx) = one_action_router();

        assert!(router.resolve("test.ping").is_some());
        assert!(router.resolve("test.nope").is_none());
        assert!(router.resolve_command("ping").is_some());
        assert!(router.resolve_command("nope").is_none());
        // Both maps point at the same handle.
        assert_eq!(
            router.resolve("test.ping").unwrap().spec().name,
            router.resolve_command("ping").unwrap().spec().name
        );
        assert_eq!(router.handles().count(), 1);
    }

    #[test]
    fn duplicate_name_rejected() {
        let (tx, _rx) = mpsc::channel(8);
        let mut router = ActionRouter::new();
        router
            .register(vec![ActionSpec::of::<Ping>()], tx.clone())
            .unwrap();
        let err = router
            .register(vec![ActionSpec::of::<DupName>()], tx)
            .unwrap_err();
        assert!(matches!(err, AppError::DuplicateAction(_)));
    }

    #[test]
    fn duplicate_command_rejected() {
        let (tx, _rx) = mpsc::channel(8);
        let mut router = ActionRouter::new();
        router
            .register(vec![ActionSpec::of::<Ping>()], tx.clone())
            .unwrap();
        let err = router
            .register(vec![ActionSpec::of::<DupCommand>()], tx)
            .unwrap_err();
        assert!(matches!(err, AppError::DuplicateCommand(_)));
    }

    #[tokio::test]
    async fn dropped_responder_gives_action_dropped() {
        let (router, mut rx) = one_action_router();
        // Actor accepts but never answers: the Request (and its Responder) is dropped.
        tokio::spawn(async move {
            while let Some(inv) = rx.recv().await {
                let _ = inv.accept::<Ping>();
            }
        });

        let handle = router.resolve("test.ping").unwrap();
        let err = handle.call(test_origin(), valid_args()).await.unwrap_err();
        assert!(matches!(err, AppError::ActionDropped));
    }

    #[tokio::test]
    async fn inbox_closed_gives_action_inbox_closed() {
        // Register, then drop the receiver so the actor side is gone.
        let (router, rx) = one_action_router();
        drop(rx);

        let handle = router.resolve("test.ping").unwrap();
        let err = handle.call(test_origin(), valid_args()).await.unwrap_err();
        assert!(matches!(err, AppError::ActionInboxClosed));
    }
}
