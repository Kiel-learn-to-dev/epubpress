pub mod ai_toc;
pub mod chunker;
pub mod client;
pub mod error;
pub mod guardrail;
pub mod orchestrator;
pub mod prompt;
pub mod protected_terms;

pub use ai_toc::{suggest_toc_layer_3a, suggest_toc_layer_3b, SuggestedChapterBreak};
pub use chunker::{build_micro_batches, estimate_vn_tokens, extract_last_sentences, TextChunk};
pub use client::FlmClient;
pub use error::AiError;
pub use guardrail::{evaluate_ai_response, ParagraphAudit};
pub use orchestrator::run_ai_proofread_with_checkpoint;
pub use protected_terms::filter_terms_for_chunk;
