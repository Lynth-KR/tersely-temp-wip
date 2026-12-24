// SPDX-License-Identifier: MIT

use super::super::rule::{Examples, Meta, Rule, RuleScope};
use super::super::verb_particle::{Except, Particle, Verb, VerbParticle, VerbParticleSpec};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static PHRASAL_VERBS: Rule = Rule {
    meta: Meta {
        name: "phrasal-verbs",
        reports_as: None,
        description: "An idiomatic phrasal verb.",
        explanation: Explanation {
            coverage: &[
                "The rule reports an idiomatic phrasal verb, such as `leave out` or `set up`.",
                "Up to two words can be between the verb and the particle, as in `set it up`.",
                "A preposition, a conjunction or a similar word between them prevents the finding.",
            ],
            reason: &[
                "The meaning of a phrasal verb does not follow from its words, and one phrasal verb can have several meanings.",
                "ASD-STE100 (Simplified Technical English), Issue 9, excludes phrasal verbs too (rule 9.3).",
            ],
            resolution: &[
                "Use one verb with the exact meaning.",
                "The message names an example, such as `omit` for `leave out`.",
            ],
        },
        message: "An idiomatic phrasal verb: '%s'. Use a verb with the exact meaning, such as %s.",
        severity: Severity::Error,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &[
                "Set up the build directory.",
                "Set it up before running tests.",
                "Set the flag up before running tests.",
                "Put the release off until Monday.",
                "We carried out the measurement.",
                "Do not leave out을 a step.",
                "Callers that need to tell them apart read the code.",
            ],
            negative: &[
                "Move each edge out of the cell.",
                "Two items were left with none out of four.",
                "User rules take precedence over defaults.",
                "These tables hold data on each glyph.",
                "Pass --made-up to filter generated names.",
                "Count items in a list and avoid write out of bounds.",
                "Choose the layout by hand over the default.",
            ],
        },
    },
    matcher: &MATCHER,
};

pub(super) static MATCHER: VerbParticle = VerbParticle::new(VerbParticleSpec {
    max_gap: 2,
    stop_words: &[
        "with", "from", "by", "to", "in", "on", "at", "for", "of", "into", "as", "than", "and", "or", "if", "when",
        "that", "which",
    ],
    verbs: &[
        Verb::new(
            &["leave", "leaves", "left", "leaving"],
            &[Particle::new("out", "omit or exclude"), Particle::new("off", "omit")],
        ),
        Verb::new(
            &["carry", "carries", "carried", "carrying"],
            &[
                Particle::new("out", "perform"),
                Particle::new("on", "continue"),
                Particle::new("over", "retain or transfer"),
            ],
        ),
        Verb::new(
            &["set", "sets", "setting"],
            &[
                Particle::new("up", "configure or create"),
                Particle::new("off", "separate"),
                Particle::new("aside", "reserve"),
            ],
        ),
        Verb::new(
            &["go", "goes", "went", "gone", "going"],
            &[
                Particle::new("on", "continue"),
                Particle::new("over", "examine"),
                Particle::new("through", "examine or pass"),
                Particle::new("away", "disappear"),
                Particle::new("back", "return"),
            ],
        ),
        Verb::new(&["find", "finds", "found", "finding"], &[Particle::new("out", "learn or determine")]),
        Verb::new(&["figure", "figures", "figured", "figuring"], &[Particle::new("out", "determine")]),
        Verb::new(&["point", "points", "pointed", "pointing"], &[Particle::new("out", "state")]),
        Verb::new(
            &["turn", "turns", "turned", "turning"],
            &[
                Particle::new("out", "prove or become"),
                Particle::new("up", "appear"),
                Particle::new("on", "enable"),
                Particle::new("off", "disable"),
            ],
        ),
        Verb::new(&["end", "ends", "ended", "ending"], &[Particle::new("up", "become")]),
        Verb::new(
            &["make", "makes", "made", "making"],
            &[Particle::new("up", "invent or form").except(Except::After("-"))],
        ),
        Verb::new(
            &["give", "gives", "gave", "given", "giving"],
            &[Particle::new("up", "stop"), Particle::new("way", "yield"), Particle::new("back", "return")],
        ),
        Verb::new(
            &["take", "takes", "took", "taken", "taking"],
            &[
                Particle::new("over", "replace").except(Except::VerbThen(&["precedence", "over"])),
                Particle::new("on", "accept"),
            ],
        ),
        Verb::new(
            &["break", "breaks", "broke", "broken", "breaking"],
            &[Particle::new("down", "divide or fail"), Particle::new("up", "divide")],
        ),
        Verb::new(
            &["bring", "brings", "brought", "bringing"],
            &[Particle::new("up", "raise"), Particle::new("about", "cause")],
        ),
        Verb::new(&["put", "puts", "putting"], &[Particle::new("off", "delay"), Particle::new("together", "assemble")]),
        Verb::new(
            &["look", "looks", "looked", "looking"],
            &[Particle::new("up", "find"), Particle::new("into", "investigate"), Particle::new("over", "examine")],
        ),
        Verb::new(
            &["fill", "fills", "filled", "filling"],
            &[Particle::new("in", "complete"), Particle::new("out", "complete")],
        ),
        Verb::new(
            &["run", "runs", "ran", "running"],
            &[Particle::new("into", "meet"), Particle::new("over", "exceed"), Particle::new("through", "examine")],
        ),
        Verb::new(&["check", "checks", "checked", "checking"], &[Particle::new("out", "examine")]),
        Verb::new(&["sort", "sorts", "sorted", "sorting"], &[Particle::new("out", "resolve")]),
        Verb::new(&["work", "works", "worked", "working"], &[Particle::new("out", "compute or resolve")]),
        Verb::new(&["shut", "shuts", "shutting"], &[Particle::new("down", "stop")]),
        Verb::new(
            &["stand", "stands", "stood", "standing"],
            &[Particle::new("for", "mean"), Particle::new("in", "replace"), Particle::new("out", "differ")],
        ),
        Verb::new(
            &["keep", "keeps", "kept", "keeping"],
            &[Particle::new("up", "maintain"), Particle::new("on", "continue")],
        ),
        Verb::new(
            &["let", "lets", "letting"],
            &[Particle::new("go", "release or relax"), Particle::new("through", "allow or pass")],
        ),
        Verb::new(&["drop", "drops", "dropped", "dropping"], &[Particle::new("out", "stop")]),
        Verb::new(&["boil", "boils", "boiled", "boiling"], &[Particle::new("down", "reduce")]),
        Verb::new(&["build", "builds", "built", "building"], &[Particle::new("up", "accumulate")]),
        Verb::new(&["pick", "picks", "picked", "picking"], &[Particle::new("up", "obtain or read")]),
        Verb::new(&["wrap", "wraps", "wrapped", "wrapping"], &[Particle::new("up", "finish")]),
        Verb::new(&["spell", "spells", "spelled", "spelling"], &[Particle::new("out", "state")]),
        Verb::new(
            &["write", "writes", "wrote", "written", "writing"],
            &[Particle::new("out", "write or state").except(Except::ParticleThen("of"))],
        ),
        Verb::new(&["rule", "rules", "ruled", "ruling"], &[Particle::new("out", "exclude")]),
        Verb::new(&["single", "singles", "singled", "singling"], &[Particle::new("out", "select")]),
        Verb::new(&["phase", "phases", "phased", "phasing"], &[Particle::new("out", "remove")]),
        Verb::new(
            &["come", "comes", "came", "coming"],
            &[
                Particle::new("across", "find"),
                Particle::new("up", "arise"),
                Particle::new("out", "appear"),
                Particle::new("off", "detach or end"),
            ],
        ),
        Verb::new(&["deal", "deals", "dealt", "dealing"], &[Particle::new("with", "handle")]),
        Verb::new(&["tell", "tells", "told", "telling"], &[Particle::new("apart", "distinguish")]),
        Verb::new(&["get", "gets", "got", "gotten", "getting"], &[Particle::new("past", "overcome or pass")]),
        Verb::new(&["hand"], &[Particle::new("over", "pass").except(Except::AfterWord("by"))]),
        Verb::new(&["hands", "handed", "handing"], &[Particle::new("over", "pass")]),
        Verb::new(&["lay", "lays", "laid", "laying"], &[Particle::new("out", "arrange")]),
        Verb::new(&["line", "lines", "lined", "lining"], &[Particle::new("up", "align")]),
        Verb::new(&["fall", "falls", "fell", "fallen", "falling"], &[Particle::new("back", "\"use as the fallback\"")]),
        Verb::new(&["show", "shows", "showed", "shown", "showing"], &[Particle::new("up", "appear")]),
        Verb::new(&["clean", "cleans", "cleaned", "cleaning"], &[Particle::new("up", "remove")]),
        Verb::new(&["split", "splits", "splitting"], &[Particle::new("up", "divide")]),
        Verb::new(&["sum", "sums", "summed", "summing"], &[Particle::new("up", "summarize")]),
        Verb::new(&["add", "adds", "added", "adding"], &[Particle::new("up", "sum"), Particle::new("together", "sum")]),
        Verb::new(
            &["cut", "cuts", "cutting"],
            &[Particle::new("off", "remove or truncate"), Particle::new("out", "remove")],
        ),
        Verb::new(&["throw", "throws", "threw", "thrown", "throwing"], &[Particle::new("away", "discard")]),
        Verb::new(&["stick", "sticks", "stuck", "sticking"], &[Particle::new("to", "follow")]),
        Verb::new(&["settle", "settles", "settled", "settling"], &[Particle::new("on", "choose")]),
        Verb::new(
            &["kick", "kicks", "kicked", "kicking"],
            &[Particle::new("in", "start"), Particle::new("off", "start")],
        ),
        Verb::new(
            &["hold", "holds", "held", "holding"],
            &[Particle::new("up", "delay"), Particle::new("on", "wait").no_gap()],
        ),
        Verb::new(
            &["spin", "spins", "spun", "spinning"],
            &[Particle::new("up", "start, launch or create"), Particle::new("down", "stop or terminate")],
        ),
        Verb::new(
            &["roll", "rolls", "rolled", "rolling"],
            &[Particle::new("out", "deploy or release"), Particle::new("back", "revert or restore")],
        ),
        Verb::new(
            &["scale", "scales", "scaled", "scaling"],
            &[Particle::new("up", "increase or expand"), Particle::new("down", "decrease or reduce")],
        ),
        Verb::new(&["back", "backs", "backed", "backing"], &[Particle::new("up", "copy, archive or support")]),
        Verb::new(&["wire", "wires", "wired", "wiring"], &[Particle::new("up", "connect or integrate")]),
        Verb::new(&["hook", "hooks", "hooked", "hooking"], &[Particle::new("up", "connect or integrate")]),
        Verb::new(&["plug", "plugs", "plugged", "plugging"], &[Particle::new("in", "connect or insert")]),
        Verb::new(&["swap", "swaps", "swapped", "swapping"], &[Particle::new("out", "replace")]),
        Verb::new(&["strip", "strips", "stripped", "stripping"], &[Particle::new("out", "remove")]),
        Verb::new(&["weed", "weeds", "weeded", "weeding"], &[Particle::new("out", "remove or eliminate")]),
        Verb::new(
            &["narrow", "narrows", "narrowed", "narrowing"],
            &[Particle::new("down", "limit, reduce or isolate")],
        ),
        Verb::new(&["zero", "zeroes", "zeroed", "zeroing"], &[Particle::new("in", "focus")]),
        Verb::new(&["iron", "irons", "ironed", "ironing"], &[Particle::new("out", "resolve or fix")]),
        Verb::new(
            &["opt", "opts", "opted", "opting"],
            &[
                Particle::new("in", "join, subscribe or enable"),
                Particle::new("out", "withdraw, unsubscribe or disable"),
            ],
        ),
    ],
});
