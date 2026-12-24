//! A critically damped spring: fast to respond, never overshoots, and can be redirected mid-move.

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub pos: f32,
    pub target: f32,
    vel: f32,
    /// Higher is quicker. About 4.7 / speed seconds to settle.
    speed: f32,
}

impl Spring {
    pub fn new(pos: f32, speed: f32) -> Self {
        Self { pos, target: pos, vel: 0.0, speed }
    }

    pub fn to(&mut self, target: f32, speed: f32) {
        self.target = target;
        self.speed = speed;
    }

    pub fn jump(&mut self, pos: f32) {
        self.pos = pos;
        self.target = pos;
        self.vel = 0.0;
    }

    /// Exact solution, so the motion is the same at 60 Hz and 240 Hz.
    pub fn step(&mut self, dt: f32) {
        let w = self.speed;
        let x = self.pos - self.target;
        let c = self.vel + w * x;
        let e = (-w * dt).exp();
        self.pos = self.target + (x + c * dt) * e;
        self.vel = (self.vel - c * w * dt) * e;
        if !self.moving() {
            self.jump(self.target);
        }
    }

    pub fn moving(&self) -> bool {
        let near = 0.002 * self.target.abs().max(1.0);
        (self.pos - self.target).abs() > near || self.vel.abs() > near * 10.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settles_without_overshoot() {
        let mut s = Spring::new(0.0, 16.0);
        s.to(100.0, 16.0);
        let mut last = 0.0;
        let mut frames = 0;
        while s.moving() {
            s.step(1.0 / 60.0);
            assert!(s.pos >= last && s.pos <= 100.0);
            last = s.pos;
            frames += 1;
            assert!(frames < 60, "must settle within a second");
        }
        assert_eq!(s.pos, 100.0);
    }

    #[test]
    fn same_path_at_any_refresh_rate() {
        let run = |hz: usize| {
            let mut s = Spring::new(0.0, 16.0);
            s.to(1.0, 16.0);
            (0..hz / 10).for_each(|_| s.step(1.0 / hz as f32));
            s.pos
        };
        assert!((run(60) - run(240)).abs() < 1e-3);
    }
}
