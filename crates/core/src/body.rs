//! What people tell Burnout about their body, and the daily targets that
//! follow from it. Kept inside the shared settings: a separate kind of record
//! would stop older versions of the app from reading any page that holds one.
use super::*;
use std::collections::BTreeMap;

/// Thirteen years of daily weigh-ins. The oldest make room for new ones.
pub const MAX_WEIGH_INS: usize = 5_000;
pub const BODY_WEIGHT_G: std::ops::RangeInclusive<u32> = 25_000..=400_000;
pub const HEIGHT_MM: std::ops::RangeInclusive<u32> = 1_000..=2_500;
pub const BIRTH_YEAR: std::ops::RangeInclusive<i32> = 1900..=2100;

choices!(Sex, Female, Male);
choices!(Activity, Low, Light, Medium, High);
choices!(Goal, Lose, Keep, Gain);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Body {
    pub height_mm: Option<u32>,
    pub birth_year: Option<i32>,
    /// Only sets a constant in the formula. None uses the middle of the two.
    pub sex: Option<Sex>,
    pub activity: Activity,
    pub goal: Goal,
    /// Grams by local day.
    pub weights: BTreeMap<String, u32>,
}
impl Default for Body {
    fn default() -> Self {
        Self {
            height_mm: None,
            birth_year: None,
            sex: None,
            activity: Activity::Light,
            goal: Goal::Keep,
            weights: BTreeMap::new(),
        }
    }
}

/// Why the plan leaves out the deficit someone asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caution {
    Underage,
    Underweight,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub kcal: u32,
    pub protein_mg: u32,
    /// Energy used on an ordinary day.
    pub burn: u32,
    pub caution: Option<Caution>,
}

impl Body {
    pub fn validate(&self) -> Result<(), String> {
        require(
            self.height_mm.is_none_or(|v| HEIGHT_MM.contains(&v))
                && self.birth_year.is_none_or(|v| BIRTH_YEAR.contains(&v))
                && self.weights.len() <= MAX_WEIGH_INS
                && self.weights.iter().all(|(day, g)| {
                    BODY_WEIGHT_G.contains(g)
                        && day
                            .parse::<NaiveDate>()
                            .is_ok_and(|d| d.to_string() == *day)
                }),
            "Check your body details.",
        )
    }

    pub fn weight(&self) -> Option<u32> {
        self.weights.values().next_back().copied()
    }

    pub fn weigh(&mut self, day: &str, grams: u32) -> Result<(), String> {
        require(
            BODY_WEIGHT_G.contains(&grams) && day.parse::<NaiveDate>().is_ok(),
            "Check your weight.",
        )?;
        self.weights.insert(day.into(), grams);
        while self.weights.len() > MAX_WEIGH_INS {
            self.weights.pop_first();
        }
        Ok(())
    }

    /// Both sides may hold weigh-ins the other has not seen. Ours win a day
    /// that both have.
    pub(crate) fn include_weights(&mut self, other: &Self) {
        for (day, grams) in &other.weights {
            self.weights.entry(day.clone()).or_insert(*grams);
        }
        while self.weights.len() > MAX_WEIGH_INS {
            self.weights.pop_first();
        }
    }

    /// Mifflin-St Jeor times an activity factor, then a moderate change for
    /// the goal. None until height, weight and birth year are known.
    pub fn plan(&self, today: &str) -> Option<Plan> {
        let year = today.parse::<NaiveDate>().ok()?.year();
        let age = year - self.birth_year?;
        if !(0..=130).contains(&age) {
            return None;
        }
        let kg = f64::from(self.weight()?) / 1000.;
        let cm = f64::from(self.height_mm?) / 10.;
        let square = (cm / 100.).powi(2);
        let (constant, floor): (f64, f64) = match self.sex {
            Some(Sex::Male) => (5., 1500.),
            Some(Sex::Female) => (-161., 1200.),
            None => (-78., 1350.),
        };
        let rest = 10. * kg + 6.25 * cm - 5. * f64::from(age) + constant;
        let burn = rest.max(500.)
            * match self.activity {
                Activity::Low => 1.2,
                Activity::Light => 1.375,
                Activity::Medium => 1.55,
                Activity::High => 1.725,
            };
        let caution = match self.goal {
            Goal::Lose if age < 18 => Some(Caution::Underage),
            Goal::Lose if kg / square < 18.5 => Some(Caution::Underweight),
            _ => None,
        };
        let goal = if caution.is_some() {
            Goal::Keep
        } else {
            self.goal
        };
        let (kcal, per_kg) = match goal {
            // About half a kilogram a week, and never below a sensible floor.
            Goal::Lose => ((burn - (burn * 0.2).min(500.)).max(floor.min(burn)), 2.),
            Goal::Keep => (burn, 1.6),
            Goal::Gain => (burn * 1.1, 1.8),
        };
        // Body fat needs little protein. Count a quarter of what is above BMI 25.
        let lean = kg.min(25. * square);
        let protein = (lean + (kg - lean) * 0.25) * per_kg;
        let round = |value: f64, to: f64| ((value / to).round() * to) as u32;
        Some(Plan {
            kcal: round(kcal, 50.).clamp(1, MAX_KCAL),
            protein_mg: round(protein, 5.) * 1000,
            burn: round(burn, 50.),
            caution,
        })
    }
}

impl AppState {
    pub fn body(&self) -> Body {
        self.settings.body.clone().unwrap_or_default()
    }
    /// Targets still as suggested should follow a new weight. Edited ones stay.
    /// A birthday moves the plan, so last year's suggestion counts too.
    pub fn follows_plan(&self, today: &str) -> bool {
        let (Some(body), Ok(day)) = (&self.settings.body, today.parse::<NaiveDate>()) else {
            return false;
        };
        let last_year = NaiveDate::from_ymd_opt(day.year() - 1, 1, 1);
        [Some(day), last_year]
            .into_iter()
            .flatten()
            .any(|day| body.plan(&day.to_string()).is_some_and(|p| self.uses(p)))
    }
    pub fn uses(&self, plan: Plan) -> bool {
        (self.settings.kcal_target, self.settings.protein_target_mg)
            == (Some(plan.kcal), Some(plan.protein_mg))
    }
    pub fn use_plan(&mut self, plan: Plan) {
        self.settings.kcal_target = Some(plan.kcal);
        self.settings.protein_target_mg = Some(plan.protein_mg);
    }
}
