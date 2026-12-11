use std::{collections::HashMap, sync::Mutex};

use tokio::sync::oneshot;
use uuid::Uuid;

#[derive(Debug, Default)]
pub struct CompletionRegistry {
    waiters: Mutex<HashMap<Uuid, oneshot::Sender<()>>>,
}

impl CompletionRegistry {
    pub fn register(&self, id: Uuid) -> oneshot::Receiver<()> {
        let (sender, receiver) = oneshot::channel();
        self.waiters.lock().unwrap().insert(id, sender);
        receiver
    }

    pub fn complete(&self, id: Uuid) {
        if let Some(sender) = self.waiters.lock().unwrap().remove(&id) {
            let _ = sender.send(());
        }
    }

    pub fn remove(&self, id: Uuid) {
        self.waiters.lock().unwrap().remove(&id);
    }
}
