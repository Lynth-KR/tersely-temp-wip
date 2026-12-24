// SPDX-License-Identifier: MIT
//! Each rule of prose has one module here.

mod ambiguity;
mod anthropomorphism;
mod assistant;
mod ceremony;
mod cliches;
mod code_name;
mod contractions;
mod em_dash;
mod empty_qualifiers;
mod germanic_verb;
mod headers;
mod hedging;
mod latin;
mod metaphor;
mod needs_rationale;
mod negative_parallelism;
mod ordinals;
mod overused;
mod passive_get;
mod passive_voice;
mod phrasal_verbs;
mod please;
mod product_centric;
mod ranges;
mod repeated_word;
mod restates_code;
mod self_praise;
mod timeless;
mod transitions;
mod tricolon;
mod vague_reasons;
mod vocabulary;
mod wordiness;

use super::rule::Rule;

/// This constant names the rule for a name of code without a mark for code.
pub(super) const CODE_NAME_ID: &str = code_name::CODE_NAME.meta.name;

/// This list contains the rules of prose in the order of their names.
pub(crate) static ALL: &[&Rule] = &[
    &ambiguity::AMBIGUITY,
    &anthropomorphism::ANTHROPOMORPHISM,
    &assistant::ASSISTANT,
    &ceremony::CEREMONY,
    &cliches::CLICHES,
    &code_name::CODE_NAME,
    &contractions::CONTRACTIONS,
    &em_dash::EM_DASH,
    &empty_qualifiers::EMPTY_QUALIFIERS,
    &germanic_verb::GERMANIC_VERB,
    &headers::HEADERS,
    &hedging::HEDGING,
    &latin::LATIN,
    &metaphor::METAPHOR,
    &needs_rationale::NEEDS_RATIONALE,
    &negative_parallelism::NEGATIVE_PARALLELISM,
    &ordinals::ORDINALS,
    &overused::OVERUSED,
    &passive_get::PASSIVE_GET,
    &passive_voice::PASSIVE_VOICE,
    &phrasal_verbs::PHRASAL_VERBS,
    &please::PLEASE,
    &product_centric::PRODUCT_CENTRIC,
    &ranges::RANGES,
    &repeated_word::REPEATED_WORD,
    &restates_code::RESTATES_CODE,
    &self_praise::SELF_PRAISE,
    &timeless::TIMELESS,
    &transitions::TRANSITIONS,
    &tricolon::TRICOLON,
    &vague_reasons::VAGUE_REASONS,
    &vocabulary::VOCABULARY,
    &wordiness::WORDINESS,
];
