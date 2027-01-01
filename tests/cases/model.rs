//! Small independent model of what the user sees, including edits that are
//! hidden by a colour layer. Replay more traces with RICE_MODEL_CASES=180.
use super::*;

const FILES: [&str; 3] = ["accent", "layout", "theme"];
const ALL: u8 = 0b111;
const LAYERS: [(&str, u8); 3] = [("Mint", 1), ("Gold", 5), ("Blue", 4)];

#[derive(Clone, Copy, Debug)]
struct Desktop {
    base: &'static str,
    layer: (&'static str, u8),
    // Bit sets describe edits on the underlying desktop and on the layer.
    base_edits: u8,
    layer_edits: u8,
}

impl Desktop {
    fn new(base: &'static str) -> Self {
        Self {
            base,
            layer: ("", 0),
            base_edits: 0,
            layer_edits: 0,
        }
    }

    fn dirty(self) -> u8 {
        (self.base_edits & !self.layer.1) | self.layer_edits
    }

    fn verify(self, h: &Home) {
        let mut dirty = vec![];
        for (i, path) in FILES.into_iter().enumerate() {
            let bit = 1 << i;
            let value = if self.dirty() & bit != 0 {
                dirty.push(path);
                "edited"
            } else if self.layer.1 & bit != 0 {
                self.layer.0
            } else {
                self.base
            };
            assert_eq!(h.read(path), value, "{path} in {self:?}");
        }
        let plan = h.json(&["plan", "A", "--json"]);
        assert_eq!(
            plan["dirty"],
            json!(dirty),
            "lost edit tracking for {self:?}"
        );
    }
}

fn trace(seed: u64) {
    let h = Home::new();
    for (name, mask) in LAYERS {
        let mut save = vec!["save", name, "--overlay"];
        for (i, path) in FILES.into_iter().enumerate() {
            if mask & (1 << i) != 0 {
                h.file(path, name);
                save.push(path);
            }
        }
        h.ok(&save);
    }
    for name in ["A", "B", "original"] {
        for path in FILES {
            h.file(path, name);
        }
        if name != "original" {
            h.ok(&["save", name, "accent", "layout", "theme"]);
        }
    }
    h.ok(&["use", "A"]);
    let mut scene = Desktop::new("A");
    let mut undo = (Desktop::new("original"), ALL);
    let mut saved = None;
    let mut random = seed;
    for step in 0..24 {
        random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
        let pick = (random >> 32) as usize % 12;
        let mut next = scene;
        let mut touched = ALL;
        let mut args = Vec::new();
        match pick {
            _ if scene.base == "original" => {
                args.push("next");
                next = Desktop::new("A");
            }
            0..=2 => {
                let layer = LAYERS[pick];
                args.extend(["use", layer.0]);
                touched = scene.layer.1 | layer.1;
                next.layer = layer;
                next.layer_edits = 0;
            }
            3 if scene.layer.1 != 0 => {
                args.push("clear-overlay");
                touched = scene.layer.1;
                next.layer = ("", 0);
                next.layer_edits = 0;
            }
            4 => {
                args.push("undo");
                (next, touched) = undo;
                // Undo restores only paths touched by the preceding switch.
                next.base_edits = (next.base_edits & touched) | (scene.base_edits & !touched);
            }
            5 => {
                args.push("reset");
                next = Desktop::new("original");
            }
            6 if saved.is_none() => {
                args.extend(["backup", "Saved"]);
                saved = Some(scene);
                touched = 0;
            }
            6 => {
                args.extend(["restore", "Saved"]);
                next = saved.unwrap();
            }
            7..=9 => {
                let i = pick - 7;
                let bit = 1 << i;
                h.file(FILES[i], "edited");
                if scene.layer.1 & bit == 0 {
                    next.base_edits |= bit;
                } else {
                    next.layer_edits |= bit;
                }
                touched = 0;
            }
            10 => {
                args.extend(["gc", "--prune"]);
                touched = 0;
            }
            _ => {
                args.push(if pick == 3 { "prev" } else { "next" });
                next = Desktop::new(if scene.base == "A" { "B" } else { "A" });
            }
        }
        eprintln!("seed={seed} step={step} {scene:?} -> {args:?}");
        if scene.dirty() & touched != 0 {
            assert!(h.fail(&args).contains("Local changes"));
            scene.verify(&h);
            args.push("--force");
        }
        if !args.is_empty() {
            h.ok(&args);
        }
        if touched != 0 {
            undo = (scene, touched);
        }
        scene = next;
        scene.verify(&h);
    }
    h.ok(&["check"]);
}

#[test]
fn overlay_round_trips_with_local_edits() {
    let cases = std::env::var("RICE_MODEL_CASES").map_or(12, |s| s.parse().unwrap());
    for seed in 1..=cases {
        trace(seed);
    }
}
