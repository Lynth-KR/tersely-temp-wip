// SPDX-License-Identifier: MIT

use super::super::engine::{Kind, RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static PHRASAL_VERBS: Rule = Rule {
    meta: Meta {
        name: "PhrasalVerbs",
        reports_as: None,
        description: "An idiomatic phrasal verb.",
        notes: &[
            "Avoid idiomatic phrasal verbs.",
            "Use the one verb that states the action.",
            "Each token is a verb, up to two non-prepositional words, and a particle whose meaning is not the two words' meaning.",
            "The one verb to use instead is in the comment of each token.",
        ],
        message: "An idiomatic phrasal verb: '%s'. Use the one verb that states the action.",
        level: Severity::Error,
        reads: Reads::Default,
        examples: Examples {
            positive: &[
                "Set up the build directory.",
                "Set it up before running tests.",
                "Set the flag up before running tests.",
                "Put the release off until Monday.",
                "We carried out the measurement.",
                "Do not leave out을 a step.",
            ],
            negative: &[
                "Move each edge out of the cell.",
                "Two items were left with none out of four.",
                "User rules take precedence over defaults.",
                "These tables hold data on each glyph.",
                "Pass --made-up to filter generated names.",
                "Count items in a list and avoid write out of bounds.",
            ],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    kind: Kind::Existence,
    ascii: true,
    ignore_case: true,
    tokens: &[
        r"\b(?:leave|leaves|left|leaving)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use omit or exclude.
        r"\b(?:leave|leaves|left|leaving)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?off\b", // Use omit.
        r"\b(?:carry|carries|carried|carrying)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use perform.
        r"\b(?:carry|carries|carried|carrying)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?on\b", // Use continue.
        r"\b(?:carry|carries|carried|carrying)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?over\b", // Use keep.
        r"\b(?:set|sets|setting)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use configure or create.
        r"\b(?:set|sets|setting)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?off\b", // Use separate.
        r"\b(?:set|sets|setting)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?aside\b", // Use reserve.
        r"\b(?:go|goes|went|gone|going)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?on\b", // Use continue.
        r"\b(?:go|goes|went|gone|going)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?over\b", // Use examine.
        r"\b(?:go|goes|went|gone|going)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?through\b", // Use examine or pass.
        r"\b(?:go|goes|went|gone|going)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?away\b", // Use disappear.
        r"\b(?:go|goes|went|gone|going)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?back\b", // Use return.
        r"\b(?:find|finds|found|finding)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use learn or determine.
        r"\b(?:figure|figures|figured|figuring)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use determine.
        r"\b(?:point|points|pointed|pointing)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use state.
        r"\b(?:turn|turns|turned|turning)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use prove or become.
        r"\b(?:turn|turns|turned|turning)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use appear.
        r"\b(?:turn|turns|turned|turning)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?on\b", // Use enable.
        r"\b(?:turn|turns|turned|turning)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?off\b", // Use disable.
        r"\b(?:end|ends|ended|ending)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use become.
        r"(?<!-)\b(?:make|makes|made|making)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use invent or form.
        r"\b(?:give|gives|gave|given|giving)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use stop.
        r"\b(?:give|gives|gave|given|giving)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?way\b", // Use yield.
        r"\b(?:give|gives|gave|given|giving)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?back\b", // Use return.
        r"\b(?:take|takes|took|taken|taking)\s+(?!precedence\s+over\b)(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?over\b", // Use replace.
        r"\b(?:take|takes|took|taken|taking)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?on\b", // Use accept.
        r"\b(?:break|breaks|broke|broken|breaking)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?down\b", // Use divide or fail.
        r"\b(?:break|breaks|broke|broken|breaking)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use divide.
        r"\b(?:bring|brings|brought|bringing)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use raise.
        r"\b(?:bring|brings|brought|bringing)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?about\b", // Use cause.
        r"\b(?:put|puts|putting)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?off\b", // Use delay.
        r"\b(?:put|puts|putting)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?together\b", // Use assemble.
        r"\b(?:look|looks|looked|looking)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use find.
        r"\b(?:look|looks|looked|looking)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?into\b", // Use investigate.
        r"\b(?:look|looks|looked|looking)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?over\b", // Use examine.
        r"\b(?:fill|fills|filled|filling)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?in\b", // Use complete.
        r"\b(?:fill|fills|filled|filling)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use complete.
        r"\b(?:run|runs|ran|running)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?into\b", // Use meet.
        r"\b(?:run|runs|ran|running)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?over\b", // Use exceed.
        r"\b(?:run|runs|ran|running)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?through\b", // Use examine.
        r"\b(?:check|checks|checked|checking)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use examine.
        r"\b(?:sort|sorts|sorted|sorting)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use resolve.
        r"\b(?:work|works|worked|working)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use compute or resolve.
        r"\b(?:shut|shuts|shutting)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?down\b", // Use stop.
        r"\b(?:stand|stands|stood|standing)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?for\b", // Use mean.
        r"\b(?:stand|stands|stood|standing)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?in\b", // Use replace.
        r"\b(?:stand|stands|stood|standing)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use differ.
        r"\b(?:keep|keeps|kept|keeping)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use maintain.
        r"\b(?:keep|keeps|kept|keeping)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?on\b", // Use continue.
        r"\b(?:let|lets|letting)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?go\b", // Use release or relax.
        r"\b(?:drop|drops|dropped|dropping)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use stop.
        r"\b(?:boil|boils|boiled|boiling)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?down\b", // Use reduce.
        r"\b(?:build|builds|built|building)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use accumulate.
        r"\b(?:pick|picks|picked|picking)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use take or read.
        r"\b(?:wrap|wraps|wrapped|wrapping)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use finish.
        r"\b(?:spell|spells|spelled|spelling)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use state.
        r"\b(?:write|writes|wrote|written|writing)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b(?!\s+of\b)", // Use write or state.
        r"\b(?:rule|rules|ruled|ruling)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use exclude.
        r"\b(?:single|singles|singled|singling)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use select.
        r"\b(?:phase|phases|phased|phasing)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use remove.
        r"\b(?:come|comes|came|coming)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?across\b", // Use find.
        r"\b(?:come|comes|came|coming)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use arise.
        r"\b(?:come|comes|came|coming)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use appear.
        r"\b(?:deal|deals|dealt|dealing)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?with\b", // Use handle.
        r"\b(?:hand|hands|handed|handing)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?over\b", // Use pass.
        r"\b(?:lay|lays|laid|laying)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use arrange.
        r"\b(?:line|lines|lined|lining)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use align.
        r"\b(?:fall|falls|fell|fallen|falling)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?back\b", // Use "use as the fallback".
        r"\b(?:show|shows|showed|shown|showing)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use appear.
        r"\b(?:clean|cleans|cleaned|cleaning)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use remove.
        r"\b(?:split|splits|splitting)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use divide.
        r"\b(?:sum|sums|summed|summing)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use summarize.
        r"\b(?:add|adds|added|adding)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use sum.
        r"\b(?:add|adds|added|adding)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?together\b", // Use sum.
        r"\b(?:cut|cuts|cutting)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?off\b", // Use remove or truncate.
        r"\b(?:cut|cuts|cutting)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use remove.
        r"\b(?:throw|throws|threw|thrown|throwing)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?away\b", // Use discard.
        r"\b(?:stick|sticks|stuck|sticking)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?to\b", // Use follow.
        r"\b(?:settle|settles|settled|settling)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?on\b", // Use choose.
        r"\b(?:kick|kicks|kicked|kicking)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?in\b", // Use start.
        r"\b(?:kick|kicks|kicked|kicking)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?off\b", // Use start.
        r"\b(?:hold|holds|held|holding)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use delay.
        r"\b(?:hold|holds|held|holding)\s+on\b", // Use wait.
        r"\b(?:spin|spins|spun|spinning)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use start, launch or create.
        r"\b(?:spin|spins|spun|spinning)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?down\b", // Use stop or terminate.
        r"\b(?:roll|rolls|rolled|rolling)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use deploy or release.
        r"\b(?:roll|rolls|rolled|rolling)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?back\b", // Use revert or restore.
        r"\b(?:scale|scales|scaled|scaling)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use increase or expand.
        r"\b(?:scale|scales|scaled|scaling)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?down\b", // Use decrease or reduce.
        r"\b(?:back|backs|backed|backing)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use copy, archive or support.
        r"\b(?:wire|wires|wired|wiring)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use connect or integrate.
        r"\b(?:hook|hooks|hooked|hooking)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?up\b", // Use connect or integrate.
        r"\b(?:plug|plugs|plugged|plugging)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?in\b", // Use connect or insert.
        r"\b(?:swap|swaps|swapped|swapping)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use replace.
        r"\b(?:strip|strips|stripped|stripping)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use remove.
        r"\b(?:weed|weeds|weeded|weeding)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use remove or eliminate.
        r"\b(?:narrow|narrows|narrowed|narrowing)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?down\b", // Use limit, reduce or isolate.
        r"\b(?:zero|zeroes|zeroed|zeroing)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?in\b", // Use focus.
        r"\b(?:iron|irons|ironed|ironing)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use resolve or fix.
        r"\b(?:opt|opts|opted|opting)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?in\b", // Use join, subscribe or enable.
        r"\b(?:opt|opts|opted|opting)\s+(?:(?!(?:with|from|by|to|in|on|at|for|of|into|as|than|and|or|if|when|that|which)\b)\w+\s+){0,2}?out\b", // Use leave, unsubscribe or disable.
    ],
    exceptions: &[],
    classes: &[],
});
