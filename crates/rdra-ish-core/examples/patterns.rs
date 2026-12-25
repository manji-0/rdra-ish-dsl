use rdra_ish_core::lifecycle::{patterns, Bounds, Scope, TransitionSystem};
use rdra_ish_core::project::load_project;
fn main() {
    let cap: usize = std::env::args().nth(1).unwrap().parse().unwrap();
    let ccap: usize = std::env::args().nth(2).unwrap().parse().unwrap();
    for p in std::env::args().skip(3) {
        println!("== {p}");
        let model = match load_project(&[std::path::PathBuf::from(&p)], None) {
            Ok(m) => m.model,
            Err(e) => {
                println!("{e}");
                continue;
            }
        };
        let mut b = Bounds::STATES;
        if std::env::var("INST").is_ok() {
            b = b.at(Bounds::VERIFY.instances);
        }
        for (_, fk) in model.foreign_keys() {
            if fk.parent == fk.child {
                b.per_entity.insert(
                    model.entities[fk.child].id.clone(),
                    Bounds::VERIFY.instances,
                );
            }
        }
        patterns::measure(
            &TransitionSystem::build(&model, b, &Scope::ALL).ts,
            cap,
            ccap,
        );
    }
}
