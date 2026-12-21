use crate::error::ApiError;
use crate::service::{
    AppService, CreateMistakeRequest, CreateWordRequest, IntentsResponse, LearnTodayResponse,
    ListMistakesQuery, ListMistakesResponse, ListWordsQuery, ListWordsResponse, MistakeDto,
    PatchWordRequest, PatternDto, PatternProgressDto, PatternResultRequest, PlantPatternRequest,
    PlantWordRequest, ProgressDto, ReviewDueQuery, ReviewDueResponse, ReviewResultRequest,
    SettingsPayload, TodayStatsResponse, TodayWordsResponse, WordDto,
};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use memup_core::{
    services::{
        enrichment::EnrichReport,
        generator::{AcceptReport, GeneratedItem},
        pattern_grade::{GradeRequest, GradeResponse},
        pattern_session::PatternSessionResponse,
    },
    taxonomy::{is_valid_topic, is_valid_track, taxonomy_payload, Cefr, TaxonomyResponse},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub async fn get_taxonomy() -> Json<TaxonomyResponse> {
    Json(taxonomy_payload())
}

pub async fn get_today_words(
    State(svc): State<Arc<dyn AppService>>,
) -> Result<Json<TodayWordsResponse>, ApiError> {
    Ok(Json(svc.today_words().await?))
}

pub async fn get_learn_today(
    State(svc): State<Arc<dyn AppService>>,
) -> Result<Json<LearnTodayResponse>, ApiError> {
    Ok(Json(svc.learn_today().await?))
}

pub async fn post_learn_plant(
    State(svc): State<Arc<dyn AppService>>,
    Json(req): Json<PlantWordRequest>,
) -> Result<Json<ProgressDto>, ApiError> {
    Ok(Json(svc.plant_word(req).await?))
}

pub async fn get_review_due(
    State(svc): State<Arc<dyn AppService>>,
    Query(query): Query<ReviewDueQuery>,
) -> Result<Json<ReviewDueResponse>, ApiError> {
    Ok(Json(svc.review_due(query).await?))
}

pub async fn post_review_result(
    State(svc): State<Arc<dyn AppService>>,
    Json(req): Json<ReviewResultRequest>,
) -> Result<Json<ProgressDto>, ApiError> {
    Ok(Json(svc.submit_review_result(req).await?))
}

pub async fn get_stats_today(
    State(svc): State<Arc<dyn AppService>>,
) -> Result<Json<TodayStatsResponse>, ApiError> {
    Ok(Json(svc.stats_today().await?))
}

pub async fn list_words(
    State(svc): State<Arc<dyn AppService>>,
    Query(query): Query<ListWordsQuery>,
) -> Result<Json<ListWordsResponse>, ApiError> {
    Ok(Json(svc.list_words(query).await?))
}

pub async fn create_word(
    State(svc): State<Arc<dyn AppService>>,
    Json(req): Json<CreateWordRequest>,
) -> Result<(StatusCode, Json<WordDto>), ApiError> {
    let created = svc.create_word(req).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn patch_word(
    State(svc): State<Arc<dyn AppService>>,
    Path(id): Path<String>,
    Json(req): Json<PatchWordRequest>,
) -> Result<Json<WordDto>, ApiError> {
    Ok(Json(svc.patch_word(&id, req).await?))
}

pub async fn post_word_known(
    State(svc): State<Arc<dyn AppService>>,
    Path(id): Path<String>,
) -> Result<Json<WordDto>, ApiError> {
    Ok(Json(svc.mark_word_known(&id).await?))
}

pub async fn post_word_reset_progress(
    State(svc): State<Arc<dyn AppService>>,
    Path(id): Path<String>,
) -> Result<Json<WordDto>, ApiError> {
    Ok(Json(svc.reset_word_progress(&id).await?))
}

#[derive(Debug, Deserialize)]
pub struct EnrichWordsRequest {
    pub ids: Vec<String>,
}

pub async fn enrich_words(
    State(svc): State<Arc<dyn AppService>>,
    Json(req): Json<EnrichWordsRequest>,
) -> Result<Json<EnrichReport>, ApiError> {
    if req.ids.is_empty() {
        return Err(ApiError::BadRequest("ids must not be empty".to_string()));
    }
    Ok(Json(svc.enrich_words(req.ids).await?))
}

#[derive(Debug, Deserialize)]
pub struct GenerateRequest {
    pub cefr: String,
    pub track: String,
    pub topic: String,
    pub count: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct GenerateResponse {
    pub items: Vec<GeneratedItem>,
}

pub async fn post_generate(
    State(svc): State<Arc<dyn AppService>>,
    Json(req): Json<GenerateRequest>,
) -> Result<Json<GenerateResponse>, ApiError> {
    let cefr = Cefr::parse(&req.cefr)
        .ok_or_else(|| ApiError::BadRequest(format!("invalid cefr '{}'", req.cefr)))?;
    let track = req.track.trim().to_ascii_lowercase();
    if !is_valid_track(&track) {
        return Err(ApiError::BadRequest(format!(
            "invalid track '{}'",
            req.track
        )));
    }
    let topic = req.topic.trim().to_ascii_lowercase();
    if !is_valid_topic(&topic) {
        return Err(ApiError::BadRequest(format!(
            "invalid topic '{}'",
            req.topic
        )));
    }
    let count = req.count.unwrap_or(10);
    if !(5..=20).contains(&count) {
        return Err(ApiError::BadRequest(
            "count must be between 5 and 20".to_string(),
        ));
    }

    let items = svc.generate(cefr, track, topic, count).await?;
    Ok(Json(GenerateResponse { items }))
}

#[derive(Debug, Deserialize)]
pub struct AcceptGeneratedRequest {
    pub items: Vec<GeneratedItem>,
    #[serde(default)]
    pub set_focus: bool,
}

pub async fn post_generate_accept(
    State(svc): State<Arc<dyn AppService>>,
    Json(req): Json<AcceptGeneratedRequest>,
) -> Result<Json<AcceptReport>, ApiError> {
    if req.items.is_empty() {
        return Err(ApiError::BadRequest("items must not be empty".to_string()));
    }
    Ok(Json(svc.accept_generated(req.items, req.set_focus).await?))
}

#[derive(Debug, Serialize)]
pub struct PatternsResponse {
    pub items: Vec<PatternDto>,
}

pub async fn get_intents(
    State(svc): State<Arc<dyn AppService>>,
) -> Result<Json<IntentsResponse>, ApiError> {
    Ok(Json(svc.list_intents().await?))
}

pub async fn get_patterns(
    State(svc): State<Arc<dyn AppService>>,
) -> Result<Json<PatternsResponse>, ApiError> {
    let items = svc.list_patterns().await?;
    Ok(Json(PatternsResponse { items }))
}

pub async fn get_patterns_session(
    State(svc): State<Arc<dyn AppService>>,
) -> Result<Json<PatternSessionResponse>, ApiError> {
    Ok(Json(svc.pattern_session().await?))
}

pub async fn post_patterns_grade(
    State(svc): State<Arc<dyn AppService>>,
    Json(req): Json<GradeRequest>,
) -> Result<Json<GradeResponse>, ApiError> {
    Ok(Json(svc.grade_pattern(req).await?))
}

pub async fn post_patterns_plant(
    State(svc): State<Arc<dyn AppService>>,
    Json(req): Json<PlantPatternRequest>,
) -> Result<Json<PatternProgressDto>, ApiError> {
    Ok(Json(svc.plant_pattern(req).await?))
}

pub async fn post_patterns_result(
    State(svc): State<Arc<dyn AppService>>,
    Json(req): Json<PatternResultRequest>,
) -> Result<Json<PatternProgressDto>, ApiError> {
    Ok(Json(svc.submit_pattern_result(req).await?))
}

pub async fn post_mistakes(
    State(svc): State<Arc<dyn AppService>>,
    Json(req): Json<CreateMistakeRequest>,
) -> Result<(StatusCode, Json<MistakeDto>), ApiError> {
    let created = svc.create_mistake(req).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn get_mistakes(
    State(svc): State<Arc<dyn AppService>>,
    Query(query): Query<ListMistakesQuery>,
) -> Result<Json<ListMistakesResponse>, ApiError> {
    Ok(Json(svc.list_mistakes(query).await?))
}

pub async fn get_settings(
    State(svc): State<Arc<dyn AppService>>,
) -> Result<Json<SettingsPayload>, ApiError> {
    Ok(Json(svc.get_settings().await?))
}

pub async fn put_settings(
    State(svc): State<Arc<dyn AppService>>,
    Json(req): Json<SettingsPayload>,
) -> Result<Json<SettingsPayload>, ApiError> {
    Ok(Json(svc.put_settings(req).await?))
}
