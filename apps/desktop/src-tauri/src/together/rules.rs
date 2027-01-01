use super::{DomainResult, conflict};
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Rules {
    difficulty: String,
    gamemode: String,
    distance: u8,
}
impl Default for Rules {
    fn default() -> Self {
        Self {
            difficulty: "easy".into(),
            gamemode: "survival".into(),
            distance: 8,
        }
    }
}
impl Rules {
    pub fn validate(&self) -> DomainResult<()> {
        if !matches!(
            self.difficulty.as_str(),
            "peaceful" | "easy" | "normal" | "hard"
        ) || !matches!(
            self.gamemode.as_str(),
            "survival" | "creative" | "adventure" | "spectator"
        ) || !(3..=32).contains(&self.distance)
        {
            return Err(conflict("Проверьте настройки мира."));
        }
        Ok(())
    }
    pub fn properties(&self) -> DomainResult<String> {
        self.validate()?;
        Ok(format!(
            "difficulty={}\ngamemode={}\nview-distance={}\nsimulation-distance={}\n",
            self.difficulty,
            self.gamemode,
            self.distance,
            self.distance.min(6)
        ))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_room_settings_are_written() {
        let mut rules = Rules {
            difficulty: "hard".into(),
            gamemode: "creative".into(),
            distance: 4,
        };
        let props = rules.properties().unwrap();
        assert!(props.contains("difficulty=hard\ngamemode=creative\n"));
        assert!(props.contains("view-distance=4\nsimulation-distance=4\n"));
        rules.distance = 40;
        assert!(rules.properties().is_err());
        rules.distance = 8;
        rules.gamemode = "survival\nother=1".into();
        assert!(rules.properties().is_err());
    }
}
