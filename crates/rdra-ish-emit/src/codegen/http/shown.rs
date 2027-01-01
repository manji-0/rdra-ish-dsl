//! What the requests to one API show: which mistakes of its handler would change an answer.

use std::collections::BTreeSet;

use super::super::ir::{FieldType, FnDecl};
use super::gaps::{Gap, Gaps};
use super::machine::Machine;
use super::plan::{Part, Plan};
use super::walk::Step;
use super::{alike_fields, creates_more, lines, part_text, places, Answer, Case};

pub(super) struct Shown<'m, 'd> {
    machine: &'m Machine<'d>,
    plan: &'m Plan<'d>,
    /// The calls that run.
    runs: usize,
    /// Per row that the call names, whether another of its entity is beside it.
    beside: Vec<bool>,
    /// The parameters and fields of a request, and the values of each.
    places: Vec<(String, Part, FieldType)>,
    values: Vec<BTreeSet<String>>,
    /// The pairs of places that hold one value in both.
    alike: BTreeSet<(usize, usize)>,
    /// Whether a request has several items.
    several: bool,
    /// Per field of an item, whether two of one request have other values.
    apart: Vec<bool>,
    /// The pairs of fields that hold one value in each further item.
    alike_further: Vec<(usize, usize)>,
    /// Whether a request with several items is refused.
    refused_further: bool,
    /// Whether two items of a request are equal.
    equal_items: bool,
}

impl<'m, 'd> Shown<'m, 'd> {
    pub fn new(machine: &'m Machine<'d>, plan: &'m Plan<'d>) -> Self {
        let places = places(machine, plan);
        let items = plan.lines.as_ref();
        Shown {
            machine,
            plan,
            runs: 0,
            beside: vec![false; machine.fns(plan.method)[0].rows.len()],
            values: vec![BTreeSet::new(); places.len()],
            alike: (0..places.len())
                .flat_map(|b| (0..b).map(move |a| (a, b)))
                // One value of the call may go to two places.
                .filter(|(a, b)| places[*a].2 == places[*b].2 && places[*a].1 != places[*b].1)
                .collect(),
            several: false,
            apart: vec![false; items.map_or(0, |l| l.first.len())],
            alike_further: items.map_or(Vec::new(), |l| alike_fields(machine, plan, l)),
            refused_further: false,
            equal_items: false,
            places,
        }
    }

    /// Notes a request that is sent.
    pub fn add(&mut self, step: &Step<'_>, case: &Case) {
        let runs = matches!(case.answer, Answer::Runs(_));
        let lines = self.plan.lines.as_ref();
        if let (Some(lines), false) = (lines, case.answer == Answer::NotRead) {
            let first = lines::first(self.machine, self.plan, lines, &step.args);
            let all: Vec<&Vec<String>> = [&first].into_iter().chain(&step.more).collect();
            self.equal_items |= (1..all.len()).any(|i| all[..i].contains(&all[i]));
            self.refused_further |= all.len() > 1 && !runs && case.answer != Answer::NoCaller;
        }
        if !runs {
            return;
        }
        self.runs += 1;
        let text = |place: &(String, Part, FieldType)| {
            part_text(self.machine, self.plan, &step.args, place.1)
        };
        let texts: Vec<String> = self.places.iter().map(text).collect();
        self.alike.retain(|(a, b)| texts[*a] == texts[*b]);
        for r in &step.beside {
            self.beside[*r] = true;
        }
        for (values, text) in self.values.iter_mut().zip(texts) {
            values.insert(text);
        }
        let Some(lines) = lines else {
            return;
        };
        self.several |= !step.more.is_empty();
        // The fields of an item are the last places.
        let sent = (0..lines.first.len()).filter(|j| lines.first[*j].is_some());
        let own = self.places.len() - sent.clone().count();
        for (values, j) in self.values[own..].iter_mut().zip(sent) {
            values.extend(step.more.iter().map(|item| item[j].clone()));
        }
        (self.alike_further).retain(|(a, b)| step.more.iter().all(|i| i[*a] == i[*b]));
        let first = lines::first(self.machine, self.plan, lines, &step.args);
        for (j, apart) in self.apart.iter_mut().enumerate() {
            *apart |= step.more.iter().any(|item| item[j] != first[j]);
        }
    }

    /// Adds what the requests do not show.
    pub fn gaps(&self, gaps: &mut Gaps) {
        let api = &self.plan.api.id;
        if self.runs == 0 {
            gaps.add(Gap::NeverRun, api);
            return;
        }
        let named = &self.machine.fns(self.plan.method)[0].rows;
        let only = (named.iter().zip(&self.beside)).filter(|(_, beside)| !**beside);
        let only: BTreeSet<String> = only
            .map(|(row, _)| format!("{api} ({})", row.entity))
            .collect();
        gaps.extend(Gap::Alone, only);
        // The key of a row that has another beside it is read, or the wrong one changes.
        let told = |(i, _): Part| self.beside.get(i).copied().unwrap_or(false);
        let fields = (self.places.iter().zip(&self.values)).skip(self.plan.params.len());
        let same = fields.filter(|((_, at, _), values)| values.len() == 1 && !told(*at));
        gaps.extend(Gap::Constant, same.map(|((name, ..), _)| name.clone()));
        self.gaps_of_items(gaps);
        let pairs = (0..self.places.len()).flat_map(|b| (0..b).map(move |a| (a, b)));
        for (a, b) in pairs.filter(|pair| self.alike.contains(pair)) {
            let [a, b] = [a, b].map(|i| self.places[i].0.as_str());
            pair(gaps, Gap::Swapped, a, b);
        }
    }

    fn gaps_of_items(&self, gaps: &mut Gaps) {
        let api = &self.plan.api.id;
        let Some(lines) = &self.plan.lines else {
            if creates_more(self.machine.port, self.plan.method) {
                gaps.add(Gap::OneRow, api);
            }
            return;
        };
        if !self.several {
            gaps.add(Gap::OneItem, api);
            return;
        }
        let name = |j: usize| format!("{}.{}", lines.item.id, lines.item.fields[j].field.wire);
        for (j, part) in lines.first.iter().enumerate() {
            if part.is_some() && !self.apart[j] && !gaps.has(Gap::Constant, &name(j)) {
                gaps.add(Gap::UnlikeFirst, name(j));
            }
        }
        for (a, b) in &self.alike_further {
            pair(gaps, Gap::SwappedFurther, &name(*a), &name(*b));
        }
        let refuses = |f: &&FnDecl| f.rows.len() > 1 || f.all_conditions().next().is_some();
        if !self.refused_further && self.machine.fns(lines.step).iter().any(refuses) {
            gaps.add(Gap::NoneRefused, api);
        }
        if !self.equal_items && lines.list.max != Some(1) {
            gaps.add(Gap::NoneEqual, api);
        }
    }
}

/// Adds two fields with one value in both, but for two that have one value each: those are named so.
fn pair(gaps: &mut Gaps, gap: Gap, a: &str, b: &str) {
    if ![a, b].iter().all(|name| gaps.has(Gap::Constant, name)) {
        gaps.add(gap, format!("{a} and {b}"));
    }
}
