use super::ApplicationRuntime;
use anyhow::Result;

impl ApplicationRuntime {
    pub async fn query_web_list(
        &self,
        invocation_id: &str,
        query: &str,
        revision: u64,
    ) -> Result<anywhere_protocol::web_plugin::WebListSnapshot> {
        self.application
            .query_web_list(invocation_id, query, revision)
            .await
    }

    pub async fn execute_web_list_action(
        &self,
        invocation_id: &str,
        revision: u64,
        item_id: &str,
        action_id: &str,
    ) -> Result<anywhere_protocol::web_plugin::WebListActionOutcome> {
        self.application
            .execute_web_list_action(invocation_id, revision, item_id, action_id)
            .await
    }

    pub fn close_web_list(&self, invocation_id: &str) -> Result<()> {
        self.application.close_web_list(invocation_id)
    }
}
