use super::*;
use std::collections::{HashMap, HashSet};

pub const MAX_FOODS: usize = 100_000;
pub const MAX_KCAL: u32 = 10_000;
pub const MAX_NUTRIENT_MG: u32 = 1_000_000;
pub const MAX_SODIUM_MG: u32 = 50_000;
/// Characters in the detail of an entry. The app and the service both check it.
pub const MAX_FOOD_DETAIL: usize = 1_000;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Nutrition {
    pub kcal: u32,
    pub protein_mg: u32,
    pub carbs_mg: u32,
    pub fat_mg: u32,
    pub fiber_mg: Option<u32>,
    pub sugar_mg: Option<u32>,
    pub sat_fat_mg: Option<u32>,
    pub sodium_mg: Option<u32>,
}

impl Nutrition {
    pub fn validate(&self) -> Result<(), String> {
        if self.kcal > MAX_KCAL
            || self.sodium_mg.is_some_and(|v| v > MAX_SODIUM_MG)
            || [
                Some(self.protein_mg),
                Some(self.carbs_mg),
                Some(self.fat_mg),
                self.fiber_mg,
                self.sugar_mg,
                self.sat_fat_mg,
            ]
            .into_iter()
            .flatten()
            .any(|n| n > MAX_NUTRIENT_MG)
        {
            return Err("Check the nutrition amounts.".into());
        }
        Ok(())
    }

    pub(crate) fn include(&mut self, other: Self) {
        fn sum(a: Option<u32>, b: Option<u32>) -> Option<u32> {
            match (a, b) {
                (Some(a), Some(b)) => Some(a.saturating_add(b)),
                _ => a.or(b),
            }
        }
        self.kcal = self.kcal.saturating_add(other.kcal);
        self.protein_mg = self.protein_mg.saturating_add(other.protein_mg);
        self.carbs_mg = self.carbs_mg.saturating_add(other.carbs_mg);
        self.fat_mg = self.fat_mg.saturating_add(other.fat_mg);
        self.fiber_mg = sum(self.fiber_mg, other.fiber_mg);
        self.sugar_mg = sum(self.sugar_mg, other.sugar_mg);
        self.sat_fat_mg = sum(self.sat_fat_mg, other.sat_fat_mg);
        self.sodium_mg = sum(self.sodium_mg, other.sodium_mg);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FoodItem {
    pub name: String,
    pub amount: String,
    pub nutrition: Nutrition,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FoodEntry {
    pub id: String,
    pub day: String,
    pub tz_offset_min: i32,
    pub at_ms: i64,
    pub name: String,
    pub detail: String,
    pub nutrition: Nutrition,
    pub source: FoodSource,
    pub edited: bool,
    pub items: Vec<FoodItem>,
}

impl FoodEntry {
    pub fn validate(&self) -> Result<(), String> {
        fn name_ok(s: &str) -> bool {
            !s.trim().is_empty() && s.chars().count() <= 200
        }
        check_id(&self.id)?;
        if self.day != local_day(self.at_ms, self.tz_offset_min)? {
            return Err("Food date does not match its time.".into());
        }
        if !name_ok(&self.name)
            || self.detail.chars().count() > MAX_FOOD_DETAIL
            || self.items.len() > 40
        {
            return Err("Invalid food details.".into());
        }
        self.nutrition.validate()?;
        for item in &self.items {
            if !name_ok(&item.name) || !name_ok(&item.amount) {
                return Err("Invalid food item.".into());
            }
            item.nutrition.validate()?;
        }
        Ok(())
    }
}

impl AppState {
    pub fn add_food(&mut self, entry: FoodEntry) -> Result<(), String> {
        entry.validate()?;
        if self.foods.len() >= MAX_FOODS || self.foods.iter().any(|f| f.id == entry.id) {
            return Err("Cannot add this food.".into());
        }
        self.local.foods.remove(&entry.id);
        self.foods.push(entry);
        Ok(())
    }

    pub fn edit_food(&mut self, entry: FoodEntry) -> Result<(), String> {
        entry.validate()?;
        let old = self
            .foods
            .iter_mut()
            .find(|f| f.id == entry.id)
            .ok_or("Food missing.")?;
        *old = entry;
        Ok(())
    }

    /// Apply just the fields changed while the food sheet was open.
    pub fn save_food_edit(
        &mut self,
        before: &FoodEntry,
        name: String,
        nutrition: Nutrition,
    ) -> Result<(), String> {
        let current = self.foods.iter().find(|f| f.id == before.id);
        let mut next = current.unwrap_or(before).clone();
        if name != before.name {
            next.name = name;
        }
        macro_rules! update {
            ($($field:ident),*) => {
                $(if nutrition.$field != before.nutrition.$field {
                    next.nutrition.$field = nutrition.$field;
                })*
            }
        }
        update!(
            kcal, protein_mg, carbs_mg, fat_mg, fiber_mg, sugar_mg, sat_fat_mg, sodium_mg
        );
        next.edited = true;
        if current.is_some() {
            self.edit_food(next)
        } else {
            self.add_food(next)
        }
    }

    pub fn delete_food(&mut self, id: &str) -> Option<FoodEntry> {
        let index = self.foods.iter().position(|f| f.id == id)?;
        let food = self.foods.remove(index);
        self.local
            .foods
            .insert(id.into(), sync::hash(&serde_json::json!(food)));
        Some(food)
    }

    pub fn foods_on<'a>(&'a self, day: &'a str) -> impl Iterator<Item = &'a FoodEntry> {
        let mut foods: Vec<_> = self.foods.iter().filter(|f| f.day == day).collect();
        foods.sort_by_key(|f| (f.at_ms, &f.id));
        foods.into_iter()
    }

    pub fn food_totals(&self, day: &str) -> Nutrition {
        let mut total = Nutrition::default();
        for f in self.foods.iter().filter(|f| f.day == day) {
            total.include(f.nutrition);
        }
        total
    }

    pub fn recent_foods(&self, limit: usize) -> Vec<&FoodEntry> {
        let mut foods: Vec<_> = self.foods.iter().collect();
        foods.sort_by_key(|f| std::cmp::Reverse((f.at_ms, &f.id)));
        let mut seen = HashSet::new();
        foods
            .into_iter()
            .filter(|f| seen.insert(f.name.trim().to_lowercase()))
            .take(limit)
            .collect()
    }

    /// Foods logged more than once, most often first, with how many times. The
    /// latest entry stands for the rest. Ties go to the more recent.
    pub fn frequent_foods(&self, limit: usize) -> Vec<(&FoodEntry, usize)> {
        let mut counts = HashMap::<String, usize>::new();
        for f in &self.foods {
            *counts.entry(f.name.trim().to_lowercase()).or_default() += 1;
        }
        let mut foods: Vec<_> = self
            .recent_foods(usize::MAX)
            .into_iter()
            .map(|f| (f, counts[&f.name.trim().to_lowercase()]))
            .filter(|(_, count)| *count > 1)
            .collect();
        foods.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        foods.truncate(limit);
        foods
    }
}
