use crate::{ActionKind, BodyProfile, PetSpecies, Rng64};

/// Visual performance of an existing action. Selection never consumes the
/// simulation's decision stream or changes the duration of a planned move.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MotionVariant {
    #[default]
    Regular,
    Prowl,
    HighStep,
    Scamper,
    Pounce,
    SniffTrail,
    Prance,
    Gallop,
    PlayBound,
    ShortHop,
    AlertHop,
    Dash,
    Binky,
    WashPaw,
    Knead,
    RubCheek,
    SniffAir,
    ShakeOff,
    PlayBow,
    Listen,
    WashFace,
    NoseWiggle,
    Inspect,
    ReachOver,
    Spring,
    GlanceUp,
    Traverse,
    Push,
}

impl MotionVariant {
    pub fn choices(species: PetSpecies, action: ActionKind) -> [Self; 3] {
        use ActionKind::{Run, Sit, Stand, Walk};
        use MotionVariant::*;
        use PetSpecies::*;
        match (species, action) {
            (Cat, Walk) => [Regular, Prowl, HighStep],
            (Cat, Run) => [Regular, Scamper, Pounce],
            (Dog, Walk) => [Regular, SniffTrail, Prance],
            (Dog, Run) => [Regular, Gallop, PlayBound],
            (Rabbit, Walk) => [Regular, ShortHop, AlertHop],
            (Rabbit, Run) => [Regular, Dash, Binky],
            (Fox, Walk) => [Regular, Prowl, HighStep],
            (Fox, Run) => [Regular, Scamper, Pounce],
            (Bear, Walk) => [Regular, SniffTrail, Prance],
            (Bear, Run) => [Regular, Gallop, PlayBound],
            (Hamster, Walk) => [Regular, ShortHop, SniffTrail],
            (Hamster, Run) => [Regular, Scamper, Dash],
            (Cat, Sit | Stand) => [WashPaw, Knead, RubCheek],
            (Dog, Sit | Stand) => [SniffAir, ShakeOff, PlayBow],
            (Rabbit, Sit | Stand) => [Listen, WashFace, NoseWiggle],
            (Fox, Sit | Stand) => [Listen, RubCheek, ShakeOff],
            (Bear, Sit | Stand) => [WashPaw, SniffAir, PlayBow],
            (Hamster, Sit | Stand) => [WashFace, NoseWiggle, Listen],
            _ => [Regular; 3],
        }
    }

    /// Portion of a ledge jump spent gathering the hind legs before takeoff.
    pub fn takeoff(self, species: PetSpecies) -> f32 {
        if self != Self::Spring {
            return 0.0;
        }
        match species {
            PetSpecies::Cat => 0.30,
            PetSpecies::Dog => 0.21,
            PetSpecies::Rabbit => 0.28,
            PetSpecies::Fox => 0.25,
            PetSpecies::Bear => 0.22,
            PetSpecies::Hamster => 0.26,
        }
    }

    pub fn stride(self, profile: BodyProfile, action: ActionKind) -> f32 {
        use MotionVariant::*;
        let factor = match self {
            Prowl => 0.82,
            HighStep => 1.10,
            Scamper => 0.69,
            Pounce => 1.23,
            SniffTrail => 1.22,
            Prance => 0.90,
            Gallop => 1.27,
            PlayBound => 1.14,
            ShortHop => 0.64,
            AlertHop => 1.17,
            Dash => 0.79,
            Binky => 1.28,
            _ => 1.0,
        };
        profile.stride_for(action) * factor
    }
}

#[derive(Clone, Debug, Default)]
struct Rotation {
    used: u8,
    last: Option<usize>,
}

impl Rotation {
    fn next(&mut self, rng: &mut Rng64, preferred: Option<usize>) -> usize {
        if self.used == 0b111 {
            self.used = 0;
        }
        let available = |&i: &usize| self.used & (1 << i) == 0 && self.last != Some(i);
        let index = preferred.filter(available).unwrap_or_else(|| {
            let start = (rng.next_u64() % 3) as usize;
            (0..3).map(|j| (start + j) % 3).find(available).unwrap()
        });
        self.used |= 1 << index;
        self.last = Some(index);
        index
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Repertoire {
    walk: Rotation,
    run: Rotation,
    rest: Rotation,
    rng: Rng64,
}

impl Repertoire {
    pub fn new(seed: u64) -> Self {
        Self {
            walk: Rotation::default(),
            run: Rotation::default(),
            rest: Rotation::default(),
            rng: Rng64::new(seed ^ 0x7151_34E7_394B_7CE5),
        }
    }

    pub fn travel(
        &mut self,
        species: PetSpecies,
        action: ActionKind,
        chasing: bool,
        quiet: bool,
    ) -> MotionVariant {
        let styles = match action {
            ActionKind::Walk => &mut self.walk,
            ActionKind::Run => &mut self.run,
            _ => return MotionVariant::Regular,
        };
        let preference = if chasing {
            Some(2)
        } else if quiet {
            Some(1)
        } else if styles.last.is_none() {
            Some(0)
        } else {
            None
        };
        MotionVariant::choices(species, action)[styles.next(&mut self.rng, preference)]
    }

    pub fn gesture(&mut self, species: PetSpecies, action: ActionKind) -> MotionVariant {
        MotionVariant::choices(species, action)[self.rest.next(&mut self.rng, None)]
    }
}
