use super::*;

pub fn seed(motions: &[anim::Animation]) -> Vec<Exercise> {
    use Kind::*;
    use Measure::*;
    let entries = [
        (
            "bent-over-row",
            "Bent-over row",
            FreeWeight,
            Reps,
            "Back",
            "Hinge at your hips. Pull the bar toward your ribs without swinging your upper body.",
        ),
        (
            "leg-press",
            "Leg press",
            Machine,
            Reps,
            "Legs",
            "Place your feet flat on the plate. Push evenly and keep a slight bend in your knees.",
        ),
        (
            "chest-press",
            "Chest press",
            Machine,
            Reps,
            "Chest & arms",
            "Set the handles at chest height. Keep your back against the pad as you press.",
        ),
        (
            "lat-pulldown",
            "Lat pulldown",
            Machine,
            Reps,
            "Back & arms",
            "Sit tall. Draw your elbows down and bring the bar toward your upper chest.",
        ),
        (
            "seated-row",
            "Seated row",
            Machine,
            Reps,
            "Back",
            "Pull toward your lower ribs. Keep your shoulders down and ease the handles back.",
        ),
        (
            "leg-extension",
            "Leg extension",
            Machine,
            Reps,
            "Front of thighs",
            "Line your knees up with the hinge. Lift slowly, then lower without dropping the stack.",
        ),
        (
            "leg-curl",
            "Seated leg curl",
            Machine,
            Reps,
            "Back of thighs",
            "Set the pad just above your heels. Curl your heels down without lifting your hips.",
        ),
        (
            "shoulder-press",
            "Dumbbell shoulder press",
            FreeWeight,
            Reps,
            "Shoulders",
            "Start with the weights at shoulder height. Press up without arching your back.",
        ),
        (
            "chest-fly",
            "Chest fly",
            Machine,
            Reps,
            "Chest",
            "Keep a soft bend in your elbows. Bring your arms together like a hug.",
        ),
        (
            "cable-row",
            "Cable row",
            Machine,
            Reps,
            "Back",
            "Keep your torso still as you pull the handle toward your waist.",
        ),
        (
            "triceps-pushdown",
            "Triceps pushdown",
            Machine,
            Reps,
            "Arms",
            "Keep your elbows by your sides. Press the handle down and let it rise slowly.",
        ),
        (
            "hip-abduction",
            "Hip abduction",
            Machine,
            Reps,
            "Hips",
            "Sit upright. Push the pads apart, pause, then slowly bring your knees together.",
        ),
        (
            "calf-raise",
            "Calf raise",
            Bodyweight,
            Reps,
            "Calves",
            "Hold a support for balance. Rise onto your toes and lower your heels slowly.",
        ),
        (
            "squat",
            "Squat",
            Bodyweight,
            Reps,
            "Legs & hips",
            "Keep your heels down. Sit back as if aiming for a chair, then stand tall.",
        ),
        (
            "pushup",
            "Push-up",
            Bodyweight,
            Reps,
            "Chest & arms",
            "Keep your body in a straight line. Start against a wall or sturdy bench if needed.",
        ),
        (
            "plank",
            "Plank",
            Bodyweight,
            Seconds,
            "Core",
            "Place your elbows under your shoulders. Keep your hips level and breathe steadily.",
        ),
        (
            "lunge",
            "Reverse lunge",
            Bodyweight,
            Reps,
            "Legs",
            "Step back and bend both knees. Push through your front foot to stand.",
        ),
        (
            "bridge",
            "Glute bridge",
            Bodyweight,
            Reps,
            "Hips",
            "Lie on your back with knees bent. Push through your feet to raise your hips.",
        ),
        (
            "crunch",
            "Crunch",
            Bodyweight,
            Reps,
            "Core",
            "Curl just your shoulders off the floor. Keep space between chin and chest.",
        ),
        (
            "curl",
            "Dumbbell curl",
            FreeWeight,
            Reps,
            "Arms",
            "Keep your elbows close to your sides. Lift without swinging, then lower slowly.",
        ),
        (
            "bench-press",
            "Dumbbell bench press",
            FreeWeight,
            Reps,
            "Chest & arms",
            "Rest your feet flat. Press both weights above your chest and lower with control.",
        ),
        (
            "lateral-raise",
            "Lateral raise",
            FreeWeight,
            Reps,
            "Shoulders",
            "Use light weights. Lift your arms out to shoulder height with a slight elbow bend.",
        ),
        (
            "goblet-squat",
            "Goblet squat",
            FreeWeight,
            Reps,
            "Legs & hips",
            "Hold one weight close to your chest. Keep it there as you sit back and stand.",
        ),
        (
            "deadlift",
            "Dumbbell deadlift",
            FreeWeight,
            Reps,
            "Hips & legs",
            "Bend your knees slightly and move your hips back. Keep the weights near your legs.",
        ),
        (
            "treadmill",
            "Treadmill walk",
            Cardio,
            Seconds,
            "Legs",
            "Start at a comfortable walking pace. Stand tall and look straight ahead.",
        ),
        (
            "bike",
            "Exercise bike",
            Cardio,
            Seconds,
            "Legs",
            "Adjust the seat so your knee stays slightly bent at the bottom of each turn.",
        ),
        (
            "rower",
            "Rowing machine",
            Cardio,
            Seconds,
            "Whole body",
            "Push with your legs first, then pull the handle. Straighten your arms before bending your knees.",
        ),
    ];
    entries
        .into_iter()
        .map(|(id, name, kind, measure, muscles, tip)| {
            let motion = motion(id);
            Exercise {
                id: id.into(),
                name: name.into(),
                kind,
                measure,
                muscles: muscles.into(),
                tip: tip.into(),
                rest_secs: None,
                animation_id: motions.iter().any(|a| a.id == motion).then_some(motion),
                custom: false,
                archived: false,
            }
        })
        .collect()
}

/// The built-in movement that shows an exercise from this list.
fn motion(exercise: &str) -> String {
    let id = match exercise {
        "curl" => "biceps-curl",
        "pushup" => "push-up",
        other => other,
    };
    format!("starter-{id}")
}

/// The movements a new diary is saved with. It stays at the first twelve: a
/// phone that has yet to sync recognises its untouched exercises by comparing
/// them with these, and linking more of them would pass for an edit. The app
/// finds all others by exercise, see [`AppState::movement`].
pub fn saved() -> Vec<anim::Animation> {
    const FIRST: [&str; 12] = [
        "squat",
        "push-up",
        "shoulder-press",
        "biceps-curl",
        "lat-pulldown",
        "bent-over-row",
        "chest-press",
        "bench-press",
        "seated-row",
        "plank",
        "lunge",
        "deadlift",
    ];
    let first = |a: &anim::Animation| FIRST.iter().any(|id| a.id == format!("starter-{id}"));
    anim::starters().into_iter().filter(first).collect()
}

impl AppState {
    /// How an exercise looks: as someone adjusted it, or as the app shows it.
    /// Built-in movements come from the app, not from the diary, so everyone
    /// has the current ones however long ago they started.
    pub fn movement(&self, x: &Exercise) -> Option<&anim::Animation> {
        match &x.animation_id {
            Some(id) => anim::starter(id).or_else(|| self.animations.iter().find(|a| a.id == *id)),
            None if !x.custom => anim::starter(&motion(&x.id)),
            None => None,
        }
    }
}
