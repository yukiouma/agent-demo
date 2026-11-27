use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    dto::*,
    error::ApiError,
    AppState,
};

/// The system prompt a conversation holds when the caller gives none.
///
/// A blank prompt is not a state the domain has: it means "unset", and the
/// default stands in for it. The same literal is the column default in
/// `migrations/0002_default_system_prompt.sql`.
pub const DEFAULT_SYSTEM_PROMPT: &str = "You are a helpful assistant";

/// Resolves the system prompt a conversation holds.
///
/// A blank prompt resolves to the default rather than to an empty preamble.
fn resolve_system_prompt(requested: &str) -> String {
    let trimmed = requested.trim();

    if trimmed.is_empty() {
        DEFAULT_SYSTEM_PROMPT.to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/conversations",
            get(list_conversations).post(create_conversation),
        )
        .route(
            "/conversations/{id}",
            get(get_conversation)
                .patch(update_conversation)
                .delete(delete_conversation),
        )
        .route("/conversations/{id}/messages", post(create_message))
        .route("/conversations/{id}/fork", post(create_fork))
        .route("/conversations/{id}/branch", post(switch_branch))
        .route("/conversations/{id}/turns", post(insert_turn))
        .route("/conversations/{id}/summaries", post(insert_summary))
}

// --- Rows -------------------------------------------------------------------

#[derive(sqlx::FromRow)]
struct ConversationRow {
    id: String,
    title: String,
    model_id: String,
    current_leaf_turn_id: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    /// The role of the active leaf. A conversation whose leaf is the system
    /// turn has no messages yet.
    leaf_role: Option<String>,
}

#[derive(sqlx::FromRow)]
struct TurnRow {
    id: String,
    conversation_id: String,
    parent_turn_id: Option<String>,
    role: String,
    model_id: String,
    created_at: DateTime<Utc>,
}

#[derive(sqlx::FromRow)]
struct PartRow {
    id: String,
    turn_id: String,
    ordinal: i32,
    kind: String,
    text: Option<String>,
    data: Option<Value>,
}

// --- Handlers ---------------------------------------------------------------

async fn list_conversations(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<ConversationDto>>, ApiError> {
    let rows = sqlx::query_as::<_, ConversationRow>(
        "SELECT c.id, c.title, c.model_id, c.current_leaf_turn_id, c.created_at, c.updated_at,
                t.role AS leaf_role
         FROM conversations c
         LEFT JOIN turns t ON t.id = c.current_leaf_turn_id
         WHERE c.owner_id = $1
         ORDER BY c.updated_at DESC",
    )
    .bind(&user.id)
    .fetch_all(&state.pool)
    .await?;

    let mut conversations = Vec::with_capacity(rows.len());
    for row in rows {
        let preview = latest_text_preview(&state, row.current_leaf_turn_id.as_deref()).await?;
        conversations.push(conversation_dto(&row, preview));
    }

    Ok(Json(conversations))
}

async fn create_conversation(
    State(state): State<AppState>,
    user: AuthUser,
    Json(request): Json<CreateConversationRequest>,
) -> Result<(StatusCode, Json<ConversationDto>), ApiError> {
    let model_id = match request.model_id {
        Some(model_id) => {
            ensure_model_exists(&state, &model_id).await?;
            model_id
        }
        None => default_model(&state).await?,
    };

    let id = Uuid::new_v4().to_string();
    let title = request
        .title
        .unwrap_or_else(|| "New conversation".to_string());
    let system_prompt = resolve_system_prompt(request.system_prompt.as_deref().unwrap_or_default());

    sqlx::query(
        "INSERT INTO conversations (id, owner_id, title, model_id)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(&id)
    .bind(&user.id)
    .bind(&title)
    .bind(&model_id)
    .execute(&state.pool)
    .await?;

    // The prompt is the conversation's system turn, and the system turn is the
    // root of the tree: every other turn hangs off it, directly or through
    // the turns above.
    let system_turn_id =
        insert_system_turn(&state, &id, &model_id, &system_prompt).await?;

    sqlx::query("UPDATE conversations SET current_leaf_turn_id = $2 WHERE id = $1")
        .bind(&id)
        .bind(&system_turn_id)
        .execute(&state.pool)
        .await?;

    let row = load_conversation(&state, &id, &user.id).await?;

    Ok((
        StatusCode::CREATED,
        Json(conversation_dto(&row, None)),
    ))
}

async fn get_conversation(
    State(state): State<AppState>,
    Path(id): Path<String>,
    user: AuthUser,
) -> Result<Json<ConversationDetail>, ApiError> {
    let row = load_conversation(&state, &id, &user.id).await?;
    let preview = latest_text_preview(&state, row.current_leaf_turn_id.as_deref()).await?;

    let turn_rows = sqlx::query_as::<_, TurnRow>(
        "SELECT id, conversation_id, parent_turn_id, role, model_id, created_at
         FROM turns
         WHERE conversation_id = $1
         ORDER BY created_at ASC, id ASC",
    )
    .bind(&id)
    .fetch_all(&state.pool)
    .await?;

    let part_rows = sqlx::query_as::<_, PartRow>(
        "SELECT p.id, p.turn_id, p.ordinal, p.kind, p.text, p.data
         FROM parts p
         JOIN turns t ON t.id = p.turn_id
         WHERE t.conversation_id = $1
         ORDER BY p.turn_id ASC, p.ordinal ASC",
    )
    .bind(&id)
    .fetch_all(&state.pool)
    .await?;

    let mut parts_by_turn: std::collections::HashMap<String, Vec<PartDto>> =
        std::collections::HashMap::new();
    for part in part_rows {
        parts_by_turn
            .entry(part.turn_id.clone())
            .or_default()
            .push(PartDto {
                id: part.id,
                turn_id: part.turn_id,
                ordinal: part.ordinal,
                kind: part.kind,
                text: part.text,
                data: part.data,
            });
    }

    let turns: Vec<TurnDto> = turn_rows
        .into_iter()
        .map(|turn| {
            let parts = parts_by_turn.remove(&turn.id).unwrap_or_default();
            TurnDto {
                id: turn.id,
                conversation_id: turn.conversation_id,
                parent_turn_id: turn.parent_turn_id,
                role: turn.role,
                model_id: turn.model_id,
                created_at: turn.created_at,
                parts,
            }
        })
        .collect();

    // The active branch is the chain from the root down to the leaf.
    let parents: std::collections::HashMap<&str, Option<&str>> = turns
        .iter()
        .map(|turn| (turn.id.as_str(), turn.parent_turn_id.as_deref()))
        .collect();

    let mut path_ids: Vec<&str> = Vec::new();
    let mut cursor = row.current_leaf_turn_id.as_deref();
    while let Some(id) = cursor {
        path_ids.push(id);
        if path_ids.len() > turns.len() {
            break;
        }
        cursor = parents.get(id).copied().flatten();
    }
    path_ids.reverse();

    let by_id: std::collections::HashMap<&str, &TurnDto> =
        turns.iter().map(|turn| (turn.id.as_str(), turn)).collect();
    let path: Vec<TurnDto> = path_ids
        .iter()
        .filter_map(|id| by_id.get(id).map(|turn| (*turn).clone()))
        .collect();

    // A summary covers a prefix of a branch, so it is useful only if the
    // branch passes through the turn it covers. The summaries of other
    // branches are kept — a fork below an old cut may need one — but they are
    // not this branch's.
    let summaries = load_summaries(&state, &id, &path_ids).await?;

    Ok(Json(ConversationDetail {
        conversation: conversation_dto(&row, preview),
        turns,
        path,
        summaries,
    }))
}

async fn update_conversation(
    State(state): State<AppState>,
    Path(id): Path<String>,
    user: AuthUser,
    Json(request): Json<UpdateConversationRequest>,
) -> Result<Json<ConversationDto>, ApiError> {
    load_conversation(&state, &id, &user.id).await?;

    if let Some(model_id) = &request.model_id {
        ensure_model_exists(&state, model_id).await?;
    }

    // The prompt is the conversation's system turn, so changing it edits that
    // turn. It is the one turn that is not append-only: it is a setting, not
    // something that was said.
    if let Some(prompt) = &request.system_prompt {
        set_system_prompt(&state, &id, &resolve_system_prompt(prompt)).await?;
    }

    sqlx::query(
        "UPDATE conversations
         SET title = COALESCE($2, title),
             model_id = COALESCE($3, model_id),
             updated_at = now()
         WHERE id = $1",
    )
    .bind(&id)
    .bind(request.title)
    .bind(request.model_id)
    .execute(&state.pool)
    .await?;

    let row = load_conversation(&state, &id, &user.id).await?;
    let preview = latest_text_preview(&state, row.current_leaf_turn_id.as_deref()).await?;

    Ok(Json(conversation_dto(&row, preview)))
}

/// Deletes a conversation and everything in it.
///
/// The turns and their parts go with it: the schema cascades from the
/// conversation to the turns and from the turns to the parts. The
/// active-branch pointer is cleared first, so that the cascade removes the
/// turns without having to reason about the foreign key that references them.
async fn delete_conversation(
    State(state): State<AppState>,
    Path(id): Path<String>,
    user: AuthUser,
) -> Result<StatusCode, ApiError> {
    load_conversation(&state, &id, &user.id).await?;

    let mut transaction = state.pool.begin().await?;

    sqlx::query("UPDATE conversations SET current_leaf_turn_id = NULL WHERE id = $1")
        .bind(&id)
        .execute(&mut *transaction)
        .await?;

    sqlx::query("DELETE FROM conversations WHERE id = $1")
        .bind(&id)
        .execute(&mut *transaction)
        .await?;

    transaction.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Continues the active branch with a new user turn.
async fn create_message(
    State(state): State<AppState>,
    Path(id): Path<String>,
    user: AuthUser,
    Json(request): Json<CreateTurnRequest>,
) -> Result<Json<TurnDto>, ApiError> {
    let conversation = load_conversation(&state, &id, &user.id).await?;

    let turn_id = request
        .turn_id
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    // The client owns the id of the message it already rendered. If the same
    // id arrives twice the request is a retry, not a conflict.
    if let Some(existing) = load_turn(&state, &id, &turn_id).await? {
        return Ok(Json(existing));
    }

    // The conversation's leaf is its system turn until it has a message.
    let is_first_turn = conversation.leaf_role.as_deref() == Some("system");

    insert_turn_row(
        &state,
        &id,
        &turn_id,
        conversation.current_leaf_turn_id.clone(),
        "user",
        &conversation.model_id,
        &request.content,
    )
    .await?;

    // Advance the active branch to the new turn, and name the conversation
    // after its first message.
    let title = if is_first_turn {
        Some(truncate(&request.content, 60))
    } else {
        None
    };

    sqlx::query(
        "UPDATE conversations
         SET current_leaf_turn_id = $2,
             title = COALESCE($3, title),
             updated_at = now()
         WHERE id = $1",
    )
    .bind(&id)
    .bind(&turn_id)
    .bind(title)
    .execute(&state.pool)
    .await?;

    Ok(Json(TurnDto {
        id: turn_id.clone(),
        conversation_id: id,
        parent_turn_id: conversation.current_leaf_turn_id,
        role: "user".to_string(),
        model_id: conversation.model_id,
        created_at: Utc::now(),
        parts: vec![PartDto {
            id: Uuid::new_v4().to_string(),
            turn_id: turn_id.clone(),
            ordinal: 0,
            kind: "text".to_string(),
            text: Some(request.content),
            data: None,
        }],
    }))
}

/// Starts a second branch from a user turn.
///
/// The fork takes the place of the turn it forks from: the new turn is that
/// turn's sibling, so the two share everything above it, and the forked turn
/// and its reply leave the branch.
async fn create_fork(
    State(state): State<AppState>,
    Path(id): Path<String>,
    user: AuthUser,
    Json(request): Json<ForkRequest>,
) -> Result<Json<TurnDto>, ApiError> {
    let conversation = load_conversation(&state, &id, &user.id).await?;

    // A fork starts from something the user said: the glossary defines it as
    // "a second branch from a user turn".
    let forked_from = match turn_role_and_parent(&state, &id, &request.fork_from_turn_id).await? {
        Some(turn) => turn,
        None => {
            return Err(ApiError::NotFound(
                "turn not found in this conversation".to_string(),
            ));
        }
    };

    if forked_from.0 != "user" {
        return Err(ApiError::BadRequest(
            "a fork must start from a user turn".to_string(),
        ));
    }

    // The fork hangs off the same parent as the turn it forks from. The first
    // message of a conversation hangs off the system turn, which is a setting
    // rather than something shown in the transcript — so a fork of it would
    // have a branch point the user cannot see, and no way back.
    let Some(parent_turn_id) = forked_from.1 else {
        return Err(ApiError::BadRequest(
            "a fork must hang off a turn with a parent".to_string(),
        ));
    };

    if parent_turn_is_system(&state, &id, &parent_turn_id).await? {
        return Err(ApiError::BadRequest(
            "the first message of a conversation cannot be forked".to_string(),
        ));
    }

    let turn_id = request
        .turn_id
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    if let Some(existing) = load_turn(&state, &id, &turn_id).await? {
        return Ok(Json(existing));
    }

    insert_turn_row(
        &state,
        &id,
        &turn_id,
        Some(parent_turn_id.clone()),
        "user",
        &conversation.model_id,
        &request.content,
    )
    .await?;

    sqlx::query(
        "UPDATE conversations
         SET current_leaf_turn_id = $2, updated_at = now()
         WHERE id = $1",
    )
    .bind(&id)
    .bind(&turn_id)
    .execute(&state.pool)
    .await?;

    Ok(Json(TurnDto {
        id: turn_id.clone(),
        conversation_id: id,
        parent_turn_id: Some(parent_turn_id),
        role: "user".to_string(),
        model_id: conversation.model_id,
        created_at: Utc::now(),
        parts: vec![PartDto {
            id: Uuid::new_v4().to_string(),
            turn_id: turn_id.clone(),
            ordinal: 0,
            kind: "text".to_string(),
            text: Some(request.content),
            data: None,
        }],
    }))
}

/// Moves the active branch pointer without creating anything.
async fn switch_branch(
    State(state): State<AppState>,
    Path(id): Path<String>,
    user: AuthUser,
    Json(request): Json<SwitchBranchRequest>,
) -> Result<Json<ConversationDto>, ApiError> {
    load_conversation(&state, &id, &user.id).await?;
    ensure_turn_in_conversation(&state, &id, &request.leaf_turn_id).await?;

    sqlx::query(
        "UPDATE conversations
         SET current_leaf_turn_id = $2, updated_at = now()
         WHERE id = $1",
    )
    .bind(&id)
    .bind(&request.leaf_turn_id)
    .execute(&state.pool)
    .await?;

    let row = load_conversation(&state, &id, &user.id).await?;
    let preview = latest_text_preview(&state, row.current_leaf_turn_id.as_deref()).await?;

    Ok(Json(conversation_dto(&row, preview)))
}

/// Inserts a turn together with its parts, in one transaction. The desktop app
/// uses this to record the agent's reply once the run has finished.
async fn insert_turn(
    State(state): State<AppState>,
    Path(id): Path<String>,
    user: AuthUser,
    Json(request): Json<InsertTurnRequest>,
) -> Result<(StatusCode, Json<TurnDto>), ApiError> {
    load_conversation(&state, &id, &user.id).await?;

    if request.role != "user" && request.role != "agent" {
        return Err(ApiError::BadRequest(format!(
            "unknown turn role: {}",
            request.role
        )));
    }

    let mut transaction = state.pool.begin().await?;

    sqlx::query(
        "INSERT INTO turns (id, conversation_id, parent_turn_id, role, model_id)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(&request.turn_id)
    .bind(&id)
    .bind(&request.parent_turn_id)
    .bind(&request.role)
    .bind(&request.model_id)
    .execute(&mut *transaction)
    .await?;

    let mut parts = Vec::with_capacity(request.parts.len());
    for (ordinal, part) in request.parts.iter().enumerate() {
        let part_id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO parts (id, turn_id, ordinal, kind, text, data)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(&part_id)
        .bind(&request.turn_id)
        .bind(ordinal as i32)
        .bind(&part.kind)
        .bind(&part.text)
        .bind(&part.data)
        .execute(&mut *transaction)
        .await?;

        parts.push(PartDto {
            id: part_id,
            turn_id: request.turn_id.clone(),
            ordinal: ordinal as i32,
            kind: part.kind.clone(),
            text: part.text.clone(),
            data: part.data.clone(),
        });
    }

    // The agent's reply is the new leaf of the branch it belongs to.
    sqlx::query(
        "UPDATE conversations
         SET current_leaf_turn_id = $2, updated_at = now()
         WHERE id = $1",
    )
    .bind(&id)
    .bind(&request.turn_id)
    .execute(&mut *transaction)
    .await?;

    transaction.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(TurnDto {
            id: request.turn_id,
            conversation_id: id,
            parent_turn_id: request.parent_turn_id,
            role: request.role,
            model_id: request.model_id,
            created_at: Utc::now(),
            parts,
        }),
    ))
}

// --- Helpers ----------------------------------------------------------------

/// Records the agent's account of the turns below a point on a branch.
///
/// The desktop app writes it, because it is the one that talks to the model
/// and so the one that can ask for a summary. The turns are not touched: a
/// summary is the agent's view of them, not a replacement for them.
async fn insert_summary(
    State(state): State<AppState>,
    Path(id): Path<String>,
    user: AuthUser,
    Json(request): Json<InsertSummaryRequest>,
) -> Result<(StatusCode, Json<SummaryDto>), ApiError> {
    load_conversation(&state, &id, &user.id).await?;
    ensure_turn_in_conversation(&state, &id, &request.upto_turn_id).await?;

    let row = sqlx::query_as::<_, (String, String, String, String, DateTime<Utc>)>(
        "INSERT INTO summaries (id, conversation_id, upto_turn_id, text)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (conversation_id, upto_turn_id)
         DO UPDATE SET text = EXCLUDED.text, created_at = now()
         RETURNING id, conversation_id, upto_turn_id, text, created_at",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&id)
    .bind(&request.upto_turn_id)
    .bind(&request.text)
    .fetch_one(&state.pool)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(SummaryDto {
            id: row.0,
            conversation_id: row.1,
            upto_turn_id: row.2,
            text: row.3,
            created_at: row.4,
        }),
    ))
}

/// The summaries that cover a prefix of the given path.
///
/// A summary is keyed by the turn it covers through, and a prefix is named by
/// its last turn, so a summary belongs to a branch exactly when the branch
/// passes through that turn. They come back shallowest cut first, because the
/// app picks the least compaction that fits.
async fn load_summaries(
    state: &AppState,
    conversation_id: &str,
    path_ids: &[&str],
) -> Result<Vec<SummaryDto>, ApiError> {
    let rows = sqlx::query_as::<_, (String, String, String, String, DateTime<Utc>)>(
        "SELECT id, conversation_id, upto_turn_id, text, created_at
         FROM summaries
         WHERE conversation_id = $1",
    )
    .bind(conversation_id)
    .fetch_all(&state.pool)
    .await?;

    let depth: std::collections::HashMap<&str, usize> = path_ids
        .iter()
        .enumerate()
        .map(|(index, id)| (*id, index))
        .collect();

    let mut summaries: Vec<SummaryDto> = rows
        .into_iter()
        .filter_map(|(id, conversation_id, upto_turn_id, text, created_at)| {
            depth.get(upto_turn_id.as_str())?;
            Some(SummaryDto {
                id,
                conversation_id,
                upto_turn_id,
                text,
                created_at,
            })
        })
        .collect();

    summaries.sort_by_key(|summary| {
        depth
            .get(summary.upto_turn_id.as_str())
            .copied()
            .unwrap_or(usize::MAX)
    });

    Ok(summaries)
}
/// Builds the wire representation of a conversation.
fn conversation_dto(row: &ConversationRow, preview: Option<String>) -> ConversationDto {
    ConversationDto {
        id: row.id.clone(),
        title: row.title.clone(),
        model_id: row.model_id.clone(),
        current_leaf_turn_id: row.current_leaf_turn_id.clone(),
        created_at: row.created_at,
        updated_at: row.updated_at,
        preview,
    }
}

async fn load_conversation(
    state: &AppState,
    id: &str,
    owner_id: &str,
) -> Result<ConversationRow, ApiError> {
    let row = sqlx::query_as::<_, ConversationRow>(
        "SELECT c.id, c.title, c.model_id, c.current_leaf_turn_id, c.created_at, c.updated_at,
                t.role AS leaf_role
         FROM conversations c
         LEFT JOIN turns t ON t.id = c.current_leaf_turn_id
         WHERE c.id = $1 AND c.owner_id = $2",
    )
    .bind(id)
    .bind(owner_id)
    .fetch_optional(&state.pool)
    .await?;

    row.ok_or_else(|| ApiError::NotFound("conversation not found".to_string()))
}

/// Inserts the turn that holds the conversation's system prompt.
///
/// It is the root of the tree: every other turn hangs off it, directly or
/// through the turns above.
async fn insert_system_turn(
    state: &AppState,
    conversation_id: &str,
    model_id: &str,
    prompt: &str,
) -> Result<String, ApiError> {
    let turn_id = Uuid::new_v4().to_string();

    let mut transaction = state.pool.begin().await?;

    sqlx::query(
        "INSERT INTO turns (id, conversation_id, parent_turn_id, role, model_id)
         VALUES ($1, $2, NULL, 'system', $3)",
    )
    .bind(&turn_id)
    .bind(conversation_id)
    .bind(model_id)
    .execute(&mut *transaction)
    .await?;

    sqlx::query(
        "INSERT INTO parts (id, turn_id, ordinal, kind, text, data)
         VALUES ($1, $2, 0, 'text', $3, NULL)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&turn_id)
    .bind(prompt)
    .execute(&mut *transaction)
    .await?;

    transaction.commit().await?;

    Ok(turn_id)
}

/// Replaces the text of the conversation's system turn.
///
/// The system turn is the one turn that is not append-only: it holds a
/// setting rather than something that was said.
async fn set_system_prompt(
    state: &AppState,
    conversation_id: &str,
    prompt: &str,
) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE parts p SET text = $2
         FROM turns t
         WHERE p.turn_id = t.id
           AND t.conversation_id = $1
           AND t.role = 'system'
           AND p.kind = 'text'
           AND p.ordinal = 0",
    )
    .bind(conversation_id)
    .bind(prompt)
    .execute(&state.pool)
    .await?;

    Ok(())
}

/// A turn's role and parent, if it belongs to the conversation.
async fn turn_role_and_parent(
    state: &AppState,
    conversation_id: &str,
    turn_id: &str,
) -> Result<Option<(String, Option<String>)>, ApiError> {
    let turn: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT role, parent_turn_id FROM turns WHERE id = $1 AND conversation_id = $2",
    )
    .bind(turn_id)
    .bind(conversation_id)
    .fetch_optional(&state.pool)
    .await?;

    Ok(turn)
}

/// Whether a turn is the conversation's system turn.
async fn parent_turn_is_system(
    state: &AppState,
    conversation_id: &str,
    turn_id: &str,
) -> Result<bool, ApiError> {
    let role: Option<String> =
        sqlx::query_scalar("SELECT role FROM turns WHERE id = $1 AND conversation_id = $2")
            .bind(turn_id)
            .bind(conversation_id)
            .fetch_optional(&state.pool)
            .await?;

    Ok(role.as_deref() == Some("system"))
}

async fn ensure_turn_in_conversation(
    state: &AppState,
    conversation_id: &str,
    turn_id: &str,
) -> Result<(), ApiError> {    let exists: Option<String> = sqlx::query_scalar(
        "SELECT id FROM turns WHERE id = $1 AND conversation_id = $2",
    )
    .bind(turn_id)
    .bind(conversation_id)
    .fetch_optional(&state.pool)
    .await?;

    exists
        .map(|_| ())
        .ok_or_else(|| ApiError::NotFound("turn not found in this conversation".to_string()))
}

async fn insert_turn_row(
    state: &AppState,
    conversation_id: &str,
    turn_id: &str,
    parent_turn_id: Option<String>,
    role: &str,
    model_id: &str,
    content: &str,
) -> Result<(), ApiError> {
    let mut transaction = state.pool.begin().await?;

    sqlx::query(
        "INSERT INTO turns (id, conversation_id, parent_turn_id, role, model_id)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(turn_id)
    .bind(conversation_id)
    .bind(parent_turn_id)
    .bind(role)
    .bind(model_id)
    .execute(&mut *transaction)
    .await?;

    sqlx::query(
        "INSERT INTO parts (id, turn_id, ordinal, kind, text, data)
         VALUES ($1, $2, 0, 'text', $3, NULL)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(turn_id)
    .bind(content)
    .execute(&mut *transaction)
    .await?;

    transaction.commit().await?;

    Ok(())
}

/// Loads a single turn with its parts, if it belongs to the conversation.
async fn load_turn(
    state: &AppState,
    conversation_id: &str,
    turn_id: &str,
) -> Result<Option<TurnDto>, ApiError> {
    let turn = sqlx::query_as::<_, TurnRow>(
        "SELECT id, conversation_id, parent_turn_id, role, model_id, created_at
         FROM turns
         WHERE id = $1 AND conversation_id = $2",
    )
    .bind(turn_id)
    .bind(conversation_id)
    .fetch_optional(&state.pool)
    .await?;

    let Some(turn) = turn else {
        return Ok(None);
    };

    let parts = sqlx::query_as::<_, PartRow>(
        "SELECT id, turn_id, ordinal, kind, text, data
         FROM parts
         WHERE turn_id = $1
         ORDER BY ordinal ASC",
    )
    .bind(turn_id)
    .fetch_all(&state.pool)
    .await?;

    Ok(Some(TurnDto {
        id: turn.id,
        conversation_id: turn.conversation_id,
        parent_turn_id: turn.parent_turn_id,
        role: turn.role,
        model_id: turn.model_id,
        created_at: turn.created_at,
        parts: parts
            .into_iter()
            .map(|part| PartDto {
                id: part.id,
                turn_id: part.turn_id,
                ordinal: part.ordinal,
                kind: part.kind,
                text: part.text,
                data: part.data,
            })
            .collect(),
    }))
}

async fn ensure_model_exists(state: &AppState, model_id: &str) -> Result<(), ApiError> {    let exists: Option<String> = sqlx::query_scalar("SELECT id FROM models WHERE id = $1")
        .bind(model_id)
        .fetch_optional(&state.pool)
        .await?;

    exists.map(|_| ()).ok_or_else(|| {
        ApiError::BadRequest(format!("unknown model: {model_id}"))
    })
}

async fn default_model(state: &AppState) -> Result<String, ApiError> {
    let model_id: Option<String> =
        sqlx::query_scalar("SELECT id FROM models ORDER BY display_name LIMIT 1")
            .fetch_optional(&state.pool)
            .await?;

    model_id.ok_or_else(|| ApiError::Internal(anyhow::anyhow!("no models are registered")))
}

/// The most recent text on the active branch, walking up from the leaf.
///
/// The system turn holds the prompt, not something that was said, so it is
/// never the preview.
async fn latest_text_preview(
    state: &AppState,
    leaf_turn_id: Option<&str>,
) -> Result<Option<String>, ApiError> {
    let Some(leaf_turn_id) = leaf_turn_id else {
        return Ok(None);
    };

    let preview: Option<String> = sqlx::query_scalar(
        "WITH RECURSIVE path(id, parent_turn_id, depth, role) AS (
             SELECT id, parent_turn_id, 0, role FROM turns WHERE id = $1
             UNION ALL
             SELECT t.id, t.parent_turn_id, path.depth + 1, t.role
             FROM turns t
             JOIN path ON t.id = path.parent_turn_id
         )
         SELECT p.text
         FROM parts p
         JOIN path ON path.id = p.turn_id
         WHERE p.kind = 'text' AND p.text IS NOT NULL AND path.role <> 'system'
         ORDER BY path.depth ASC, p.ordinal DESC
         LIMIT 1",
    )
    .bind(leaf_turn_id)
    .fetch_optional(&state.pool)
    .await?;

    Ok(preview.map(|text| truncate(&text, 80)))
}

fn truncate(text: &str, limit: usize) -> String {
    let cleaned = text.trim();
    if cleaned.chars().count() <= limit {
        return cleaned.to_string();
    }

    let mut truncated: String = cleaned.chars().take(limit).collect();
    truncated.push('…');
    truncated
}
