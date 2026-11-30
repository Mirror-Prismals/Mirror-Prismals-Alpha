//! Source-time hand observation. Single-owner version of the prototype's atomic snapshots.
#![allow(non_snake_case)]
#[derive(Clone, Copy, Default)]
struct HandPoint {
    seconds: f64,
    position: f64,
}
#[derive(Clone, Copy, Default)]
struct Delivery {
    clock: f64,
    sourceSpan: f64,
    lateness: f64,
}
pub(crate) struct Observer {
    history: [HandPoint; 512],
    count: usize,
    epoch: u64,
    reset_serial: u64,
    sourceTime: f64,
    sourcePosition: f64,
    fittedVelocity: f64,
    observedMin: f64,
    observedMax: f64,
    lastFastSourceTime: f64,
    fitNoise: f64,
    oppositeTravel: f64,
    lastMotionTime: f64,
    motionCadence: f64,
    producerWasStationary: bool,
    producerIntent: u64,
    version: u64,
    observed_epoch: u64,
    observed_intent: u64,
    observed_stationary: bool,
    observed_position: f64,
    observed_fit: f64,
    observed_velocity: f64,
    observed_min: f64,
    observed_max: f64,
    observed_time: f64,
    observed_noise: f64,
    pub audioEpoch: u64,
    audioObservation: u64,
    audioIntent: u64,
    historyResetSerial: u64,
    pub smoothReference: f64,
    pub smoothReferenceVelocity: f64,
    pub meanReferenceVelocity: f64,
    pub fastUntilClock: f64,
    pub handOrigin: f64,
    pub handPosition: f64,
    pub handFit: f64,
    pub handVelocity: f64,
    pub handMin: f64,
    pub handMax: f64,
    pub handNoise: f64,
    pub handClock: f64,
    pub clockOffset: f64,
    lastArrivalClock: f64,
    pub latestSourceTime: f64,
    deliveries: [Delivery; 256],
    deliveryIndex: usize,
    pub desiredLookback: f64,
    pub timingLookback: f64,
    deliveryCadence: f64,
    pub handStationary: bool,
    pub stationaryAnchored: bool,
    clockReady: bool,
    pub haveObservation: bool,
}
impl Default for Observer {
    fn default() -> Self {
        Self {
            history: [HandPoint::default(); 512],
            count: 0,
            epoch: 0,
            reset_serial: 0,
            sourceTime: 0.,
            sourcePosition: 0.,
            fittedVelocity: 0.,
            observedMin: 0.,
            observedMax: 0.,
            lastFastSourceTime: -100.,
            fitNoise: 0.,
            oppositeTravel: 0.,
            lastMotionTime: 0.,
            motionCadence: 0.008,
            producerWasStationary: false,
            producerIntent: 0,
            version: 0,
            observed_epoch: 0,
            observed_intent: 0,
            observed_stationary: false,
            observed_position: 0.,
            observed_fit: 0.,
            observed_velocity: 0.,
            observed_min: 0.,
            observed_max: 0.,
            observed_time: 0.,
            observed_noise: 0.,
            audioEpoch: 0,
            audioObservation: 0,
            audioIntent: 0,
            historyResetSerial: 0,
            smoothReference: 0.,
            smoothReferenceVelocity: 0.,
            meanReferenceVelocity: 0.,
            fastUntilClock: 0.,
            handOrigin: 0.,
            handPosition: 0.,
            handFit: 0.,
            handVelocity: 0.,
            handMin: 0.,
            handMax: 0.,
            handNoise: 0.,
            handClock: 0.,
            clockOffset: 0.,
            lastArrivalClock: 0.,
            latestSourceTime: 0.,
            deliveries: [Delivery::default(); 256],
            deliveryIndex: 0,
            desiredLookback: 0.012,
            timingLookback: 0.012,
            deliveryCadence: 0.,
            handStationary: false,
            stationaryAnchored: false,
            clockReady: false,
            haveObservation: false,
        }
    }
}
impl Observer {
    pub fn observe(&mut self, epoch: u64, delta: f64, interval: f64) {
        let mut intentChanged = false;
        if epoch != self.epoch {
            intentChanged = true;
            self.epoch = epoch;
            self.reset_serial = self.historyResetSerial;
            self.count = 1;
            self.history[0] = HandPoint::default();
            self.sourceTime = 0.;
            self.sourcePosition = 0.;
            self.fittedVelocity = 0.;
            self.observedMin = 0.;
            self.observedMax = 0.;
            self.lastFastSourceTime = -100.;
            self.fitNoise = 0.;
            self.oppositeTravel = 0.;
            self.lastMotionTime = 0.;
            self.motionCadence = 0.008;
        }
        if self.reset_serial != self.historyResetSerial {
            intentChanged = true;
            self.reset_serial = self.historyResetSerial;
            self.count = 1;
            self.history[0] = HandPoint {
                seconds: self.sourceTime,
                position: self.sourcePosition,
            };
            self.fittedVelocity = 0.;
            self.lastFastSourceTime = -100.;
            self.fitNoise = 0.;
            self.oppositeTravel = 0.;
            self.lastMotionTime = self.sourceTime;
            self.motionCadence = 0.008;
        }
        let previousPosition = self.sourcePosition;
        if self.producerWasStationary && delta.abs() > 1e-8 {
            self.count = 1;
            self.history[0] = HandPoint {
                seconds: self.sourceTime,
                position: self.sourcePosition,
            };
            self.fittedVelocity = 0.;
            self.oppositeTravel = 0.;
            intentChanged = true;
        }
        if self.fittedVelocity.abs() < 0.015 && delta.abs() > 1e-6 {
            intentChanged = true;
        }
        self.sourceTime += interval;
        self.sourcePosition += delta;
        if delta.abs() > 1e-8 {
            self.motionCadence = (self.motionCadence * 0.95)
                .max(self.sourceTime - self.lastMotionTime)
                .clamp(0.008, 0.250);
            self.lastMotionTime = self.sourceTime;
        }
        if delta * self.fittedVelocity < 0. {
            self.oppositeTravel += delta.abs();
        } else if delta * self.fittedVelocity > 0. {
            self.oppositeTravel = 0.;
        }
        let reversalThreshold = (3. * self.fitNoise).min(0.003).max(0.0003);
        if delta * self.fittedVelocity < 0. && self.oppositeTravel >= reversalThreshold {
            intentChanged = true;
            self.oppositeTravel = 0.;
            self.count = 1;
            self.history[0] = HandPoint {
                seconds: self.sourceTime - interval,
                position: previousPosition,
            };
        }
        if self.count == 512 {
            self.history.copy_within(1..512, 0);
            self.count -= 1;
        }
        self.history[self.count] = HandPoint {
            seconds: self.sourceTime,
            position: self.sourcePosition,
        };
        self.count += 1;
        while self.count > 2 && self.history[1].seconds < self.sourceTime - 0.250 {
            self.history.copy_within(1..self.count, 0);
            self.count -= 1;
        }
        if self.fittedVelocity.abs() > 0.25 {
            self.lastFastSourceTime = self.sourceTime;
        }
        let fitWindow = if self.sourceTime - self.lastFastSourceTime < 0.400 {
            0.100
        } else {
            0.220
        };
        let mut first = 0;
        while first + 2 < self.count
            && self.history[first + 1].seconds < self.sourceTime - fitWindow
        {
            first += 1;
        }
        let (mut meanT, mut meanP) = (0., 0.);
        for h in &self.history[first..self.count] {
            meanT += h.seconds - self.sourceTime;
            meanP += h.position;
        }
        let n = (self.count - first) as f64;
        meanT /= n;
        meanP /= n;
        let (mut variance, mut covariance) = (0., 0.);
        for h in &self.history[first..self.count] {
            let t = h.seconds - self.sourceTime - meanT;
            variance += t * t;
            covariance += t * (h.position - meanP);
        }
        self.fittedVelocity = if variance > 1e-14 {
            (covariance / variance).clamp(-16., 16.)
        } else {
            0.
        };
        let fittedPosition = meanP - self.fittedVelocity * meanT;
        let mut residualSum = 0.;
        for h in &self.history[first..self.count] {
            let residual =
                h.position - (fittedPosition + self.fittedVelocity * (h.seconds - self.sourceTime));
            residualSum += residual * residual;
        }
        self.fitNoise = (residualSum / n).sqrt();
        self.observedMin = self.observedMin.min(self.sourcePosition);
        self.observedMax = self.observedMax.max(self.sourcePosition);
        self.version += 2;
        self.observed_epoch = epoch;
        if intentChanged && delta.abs() > 1e-6 {
            self.producerIntent += 1;
        }
        self.observed_intent = self.producerIntent;
        self.producerWasStationary =
            self.sourceTime - self.lastMotionTime >= 0.075f64.max(self.motionCadence * 1.5);
        self.observed_stationary = self.producerWasStationary;
        self.observed_position = self.sourcePosition;
        self.observed_fit = fittedPosition;
        self.observed_velocity = self.fittedVelocity;
        self.observed_min = self.observedMin;
        self.observed_max = self.observedMax;
        self.observed_time = self.sourceTime;
        self.observed_noise = self.fitNoise;
    }
    pub fn read(&mut self, light: bool) {
        if self.version == self.audioObservation || self.observed_epoch != self.audioEpoch {
            return;
        }
        if self.observed_intent != self.audioIntent {
            self.audioIntent = self.observed_intent;
            self.fastUntilClock = self.handClock + 0.180;
        }
        let time = self.observed_time;
        let candidateOffset = self.handClock - time;
        let arrivalSpan = self.handClock - self.lastArrivalClock;
        let sourceSpan = time - self.latestSourceTime;
        let coherentLightBatch = light
            && sourceSpan > 0.
            && (sourceSpan - arrivalSpan).abs() < 0.020f64.max(arrivalSpan * 0.20)
            && (self.observed_position - self.handPosition).abs()
                > 0.0001f64.max(sourceSpan * 0.005);
        let resumed = self.clockReady
            && !coherentLightBatch
            && arrivalSpan > (0.050 + 2. * self.deliveryCadence).clamp(0.120, 0.500);
        let discontinuity = !self.clockReady || time < self.latestSourceTime || resumed;
        let (mut f, mut v) = (self.observed_fit, self.observed_velocity);
        if discontinuity {
            self.clockOffset = candidateOffset;
            self.clockReady = true;
            self.desiredLookback = 0.012;
            self.timingLookback = 0.012;
            self.deliveryCadence = 0.;
            for sample in &mut self.deliveries {
                sample.clock = -1.;
            }
            if resumed {
                self.historyResetSerial += 1;
                f = self.observed_position;
                v = 0.;
                self.fastUntilClock = self.handClock + 0.180;
            }
        } else if candidateOffset < self.clockOffset {
            self.clockOffset = candidateOffset;
        } else if candidateOffset - self.clockOffset > 0.020 {
            let elapsed = (self.handClock - self.lastArrivalClock).max(0.);
            self.clockOffset += (0.00005 * elapsed).min(candidateOffset - self.clockOffset - 0.020);
        }
        if !discontinuity {
            self.deliveries[self.deliveryIndex % 256] = Delivery {
                clock: self.handClock,
                sourceSpan: (time - self.latestSourceTime).max(0.),
                lateness: (candidateOffset - self.clockOffset).max(0.),
            };
            self.deliveryIndex += 1;
            let (mut maxSpan, mut maxAge) = (0.0f64, 0.0f64);
            for sample in &self.deliveries {
                if sample.clock >= self.handClock - 0.750 {
                    maxSpan = maxSpan.max(sample.sourceSpan);
                    maxAge = maxAge.max(sample.lateness);
                }
            }
            self.deliveryCadence = maxSpan;
            self.desiredLookback = (maxSpan + maxAge + 0.010).clamp(0.012, 0.250);
            self.timingLookback = self.timingLookback.max(self.desiredLookback);
        }
        self.lastArrivalClock = self.handClock;
        self.latestSourceTime = time;
        self.audioObservation = self.version;
        self.handPosition = self.observed_position;
        self.handFit = f;
        self.handVelocity = v;
        self.handMin = self.observed_min;
        self.handMax = self.observed_max;
        self.handNoise = self.observed_noise;
        self.handStationary = self.observed_stationary;
        if !self.handStationary {
            self.stationaryAnchored = false;
        }
        self.haveObservation = true;
    }
    pub fn reset(&mut self, origin: f64) {
        self.handOrigin = origin;
        self.smoothReference = origin;
        self.smoothReferenceVelocity = 0.;
        self.meanReferenceVelocity = 0.;
        self.audioIntent = 0;
        self.fastUntilClock = 0.180;
        self.handPosition = 0.;
        self.handFit = 0.;
        self.handVelocity = 0.;
        self.handMin = 0.;
        self.handMax = 0.;
        self.handNoise = 0.;
        self.handClock = 0.;
        self.clockOffset = 0.;
        self.lastArrivalClock = 0.;
        self.latestSourceTime = 0.;
        self.desiredLookback = 0.012;
        self.timingLookback = 0.012;
        self.deliveryCadence = 0.;
        self.handStationary = false;
        self.stationaryAnchored = false;
        for sample in &mut self.deliveries {
            sample.clock = -1.;
        }
        self.deliveryIndex = 0;
        self.clockReady = false;
        self.haveObservation = false;
        self.audioObservation = 0;
    }
    pub fn reference(&self) -> (f64, f64, bool) {
        if !self.haveObservation {
            return (self.handOrigin, 0., false);
        }
        let age = self.handClock - self.clockOffset - self.latestSourceTime;
        let mut relative = self.handFit + self.handVelocity * (age - self.timingLookback);
        let mut velocity = self.handVelocity;
        let endpoint = age >= self.timingLookback;
        if endpoint {
            relative = self.handPosition;
            velocity = 0.;
        } else {
            let uncertainty = (2. * self.handNoise).clamp(0.00005, 0.003);
            if relative < self.handMin - uncertainty || relative > self.handMax + uncertainty {
                velocity = 0.;
            }
            relative = relative.clamp(self.handMin - uncertainty, self.handMax + uncertainty);
        }
        (self.handOrigin + relative, velocity, endpoint)
    }
}
