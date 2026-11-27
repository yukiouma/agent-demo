use std::sync::{Arc, RwLock};

use anyhow::Context;
use reqwest::Method;
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::dto::{
    ConversationDetail, ConversationDto, InsertTurnRequest, ModelDto, SummaryDto, TurnDto, UserDto,
};

/// The desktop app's client for the axum server.
///
/// The app holds the user's credential in memory and sends it as HTTP Basic
/// auth on every request; the server owns the database.
#[derive(Clone)]
pub struct ServerClient {
    http: reqwest::Client,
    base_url: String,
    credentials: Arc<RwLock<Option<(String, String)>>>,
}

impl ServerClient {
    pub fn new(base_url: String) -> Self {
        Self {
            http: reqwest::Client::new(),
            base_url,
            credentials: Arc::new(RwLock::new(None)),
        }
    }

    fn credentials(&self) -> Option<(String, String)> {
        self.credentials
            .read()
            .ok()
            .and_then(|guard| guard.clone())
    }

    fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        let url = format!("{}{}", self.base_url, path);
        let builder = self.http.request(method, url);

        match self.credentials() {
            Some((username, password)) => builder.basic_auth(username, Some(password)),
            None => builder,
        }
    }

    async fn send<T: DeserializeOwned>(
        &self,
        request: reqwest::RequestBuilder,
        what: &str,
    ) -> anyhow::Result<T> {
        let response = request
            .send()
            .await
            .with_context(|| format!("{what}: could not reach the server"))?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();

        if !status.is_success() {
            anyhow::bail!("{what}: server returned {status}: {body}");
        }

        serde_json::from_str(&body).with_context(|| format!("{what}: could not read the reply"))
    }

    async fn send_json<T: DeserializeOwned, B: Serialize>(
        &self,
        method: Method,
        path: &str,
        body: &B,
        what: &str,
    ) -> anyhow::Result<T> {
        let request = self.request(method, path).json(body);
        self.send(request, what).await
    }

    // --- routes --------------------------------------------------------------

    pub async fn login(&self, username: &str, password: &str) -> anyhow::Result<UserDto> {
        #[derive(serde::Serialize)]
        struct LoginRequest<'a> {
            username: &'a str,
            password: &'a str,
        }

        let user: UserDto = self
            .send_json(
                Method::POST,
                "/auth/login",
                &LoginRequest { username, password },
                "login",
            )
            .await?;

        *self
            .credentials
            .write()
            .expect("credentials poisoned") = Some((username.to_string(), password.to_string()));

        Ok(user)
    }

    pub fn clear_credentials(&self) {
        *self
            .credentials
            .write()
            .expect("credentials poisoned") = None;
    }

    pub async fn list_models(&self) -> anyhow::Result<Vec<ModelDto>> {
        self.send(self.request(Method::GET, "/models"), "list models")
            .await
    }

    pub async fn list_conversations(&self) -> anyhow::Result<Vec<ConversationDto>> {
        self.send(
            self.request(Method::GET, "/conversations"),
            "list conversations",
        )
        .await
    }

    pub async fn create_conversation(
        &self,
        title: Option<String>,
        system_prompt: Option<String>,
        model_id: Option<String>,
    ) -> anyhow::Result<ConversationDto> {
        #[derive(Serialize)]
        struct Body {
            title: Option<String>,
            system_prompt: Option<String>,
            model_id: Option<String>,
        }

        self.send_json(
            Method::POST,
            "/conversations",
            &Body {
                title,
                system_prompt,
                model_id,
            },
            "create conversation",
        )
        .await
    }

    pub async fn get_conversation(&self, id: &str) -> anyhow::Result<ConversationDetail> {
        self.send(
            self.request(Method::GET, &format!("/conversations/{id}")),
            "load conversation",
        )
        .await
    }

    pub async fn update_conversation(
        &self,
        id: &str,
        title: Option<String>,
        system_prompt: Option<String>,
        model_id: Option<String>,
    ) -> anyhow::Result<ConversationDto> {
        #[derive(Serialize)]
        struct Body {
            title: Option<String>,
            system_prompt: Option<String>,
            model_id: Option<String>,
        }

        self.send_json(
            Method::PATCH,
            &format!("/conversations/{id}"),
            &Body {
                title,
                system_prompt,
                model_id,
            },
            "update conversation",
        )
        .await
    }

    pub async fn post_message(
        &self,
        conversation_id: &str,
        content: &str,
        turn_id: &str,
    ) -> anyhow::Result<TurnDto> {
        #[derive(Serialize)]
        struct Body<'a> {
            content: &'a str,
            turn_id: &'a str,
        }

        self.send_json(
            Method::POST,
            &format!("/conversations/{conversation_id}/messages"),
            &Body { content, turn_id },
            "send message",
        )
        .await
    }

    pub async fn post_fork(
        &self,
        conversation_id: &str,
        fork_from_turn_id: &str,
        content: &str,
        turn_id: &str,
    ) -> anyhow::Result<TurnDto> {
        #[derive(Serialize)]
        struct Body<'a> {
            fork_from_turn_id: &'a str,
            content: &'a str,
            turn_id: &'a str,
        }

        self.send_json(
            Method::POST,
            &format!("/conversations/{conversation_id}/fork"),
            &Body {
                fork_from_turn_id,
                content,
                turn_id,
            },
            "fork conversation",
        )
        .await
    }

    pub async fn post_branch(
        &self,
        conversation_id: &str,
        leaf_turn_id: &str,
    ) -> anyhow::Result<ConversationDto> {
        #[derive(Serialize)]
        struct Body<'a> {
            leaf_turn_id: &'a str,
        }

        self.send_json(
            Method::POST,
            &format!("/conversations/{conversation_id}/branch"),
            &Body { leaf_turn_id },
            "switch branch",
        )
        .await
    }

    pub async fn post_turn(
        &self,
        conversation_id: &str,
        request: &InsertTurnRequest,
    ) -> anyhow::Result<TurnDto> {
        self.send_json(
            Method::POST,
            &format!("/conversations/{conversation_id}/turns"),
            request,
            "save turn",
        )
        .await
    }

    /// Records the agent's account of the turns below a point on a branch.
    ///
    /// The turns are not touched: a summary is the agent's view of them, not
    /// a replacement for them.
    pub async fn post_summary(
        &self,
        conversation_id: &str,
        upto_turn_id: &str,
        text: &str,
    ) -> anyhow::Result<SummaryDto> {
        #[derive(Serialize)]
        struct Body<'a> {
            upto_turn_id: &'a str,
            text: &'a str,
        }

        self.send_json(
            Method::POST,
            &format!("/conversations/{conversation_id}/summaries"),
            &Body {
                upto_turn_id,
                text,
            },
            "save summary",
        )
        .await
    }

    /// Deletes a conversation and everything in it.
    ///
    /// The reply is a 204 with no body, so this does not go through `send`.
    pub async fn delete_conversation(&self, id: &str) -> anyhow::Result<()> {
        let response = self
            .request(Method::DELETE, &format!("/conversations/{id}"))
            .send()
            .await
            .with_context(|| "delete conversation: could not reach the server")?;

        let status = response.status();

        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            anyhow::bail!("delete conversation: server returned {status}: {body}");
        }

        Ok(())
    }
}
