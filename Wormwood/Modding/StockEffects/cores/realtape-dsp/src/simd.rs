//! Explicit lane order matches the prototype's FIR reductions. NEON is mandatory
//! on aarch64; other targets use a safe scalar implementation with the same order.
#[inline]
pub fn fir_dot(c: &[f64], h: &[f64], n: usize) -> f64 {
    assert!(c.len() >= n && h.len() >= n && n > 0);
    #[cfg(target_arch = "aarch64")]
    // SAFETY: lengths checked above. Vector loop stops before the midpoint;
    // each forward/reversed two-lane load stays within 0..n.
    unsafe {
        return arm::fir_dot(c.as_ptr(), h.as_ptr(), n);
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        let mid = n / 2;
        let mut a = [0.; 2];
        let mut b = [0.; 2];
        let mut i = 0;
        while i + 3 < mid {
            a[0] += c[i] * (h[i] + h[n - 1 - i]);
            a[1] += c[i + 1] * (h[i + 1] + h[n - 2 - i]);
            b[0] += c[i + 2] * (h[i + 2] + h[n - 3 - i]);
            b[1] += c[i + 3] * (h[i + 3] + h[n - 4 - i]);
            i += 4;
        }
        let mut y = (a[0] + a[1]) + (b[0] + b[1]);
        while i < mid {
            y += c[i] * (h[i] + h[n - 1 - i]);
            i += 1;
        }
        y + c[mid] * h[mid]
    }
}
#[inline]
pub fn dot4(c: &[f32], h: &[f32], n: usize) -> f32 {
    assert!(c.len() >= n && h.len() >= n);
    #[cfg(target_arch = "aarch64")]
    // SAFETY: the loop uses complete groups of four inside the checked slices.
    unsafe {
        return arm::dot4(c.as_ptr(), h.as_ptr(), n);
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        let mut a = [0f32; 4];
        let mut i = 0;
        while i + 3 < n {
            for k in 0..4 {
                a[k] += c[i + k] * h[i + k];
            }
            i += 4;
        }
        let mut y = (a[0] + a[1]) + (a[2] + a[3]);
        while i < n {
            y += c[i] * h[i];
            i += 1;
        }
        y
    }
}
#[inline]
pub fn halfband(c: &[f32], h: &[f32], n: usize, mid: usize) -> f32 {
    assert!(h.len() >= n && mid < n && c.len() <= mid / 2);
    #[cfg(target_arch = "aarch64")]
    // SAFETY: coefficients cover one half of an odd-length halfband FIR. Both
    // four-lane stride-two gathers remain inside the n-sample history.
    unsafe {
        return arm::halfband(c.as_ptr(), c.len(), h.as_ptr(), n, mid);
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        let mut a = [0f32; 4];
        let mut j = 0;
        while j + 3 < c.len() {
            for k in 0..4 {
                let i = 1 + 2 * (j + k);
                a[k] += c[j + k] * (h[i] + h[n - 1 - i]);
            }
            j += 4;
        }
        let mut y = 0.5 * h[mid] + ((a[0] + a[1]) + (a[2] + a[3]));
        while j < c.len() {
            let i = 1 + 2 * j;
            y += c[j] * (h[i] + h[n - 1 - i]);
            j += 1;
        }
        y
    }
}
#[inline]
pub fn interpolate(transposed: &[f64], h: &[f64], out: &mut [f64], factor: usize) {
    assert!(
        factor % 2 == 0 && transposed.len() >= 65 * factor && h.len() >= 65 && out.len() >= factor
    );
    #[cfg(target_arch = "aarch64")]
    // SAFETY: each phase pair is inside the checked factor-wide row; all 65
    // rows and both output lanes fit their slices, and output cannot alias input.
    unsafe {
        arm::interpolate(transposed.as_ptr(), h.as_ptr(), out.as_mut_ptr(), factor);
    }
    #[cfg(not(target_arch = "aarch64"))]
    for s in 0..factor {
        let mut sum = 0.;
        for k in 0..65 {
            sum += transposed[k * factor + s] * h[k];
        }
        out[s] = sum;
    }
}
#[cfg(target_arch = "aarch64")]
mod arm {
    use std::arch::aarch64::*;
    #[inline(always)]
    pub unsafe fn fir_dot(c: *const f64, h: *const f64, n: usize) -> f64 {
        let mid = n / 2;
        let mut a = vdupq_n_f64(0.);
        let mut b = vdupq_n_f64(0.);
        let mut i = 0;
        while i + 3 < mid {
            let r0 = vld1q_f64(h.add(n - i - 2));
            let r1 = vld1q_f64(h.add(n - i - 4));
            let r0 = vextq_f64::<1>(r0, r0);
            let r1 = vextq_f64::<1>(r1, r1);
            a = vaddq_f64(
                a,
                vmulq_f64(vld1q_f64(c.add(i)), vaddq_f64(vld1q_f64(h.add(i)), r0)),
            );
            b = vaddq_f64(
                b,
                vmulq_f64(
                    vld1q_f64(c.add(i + 2)),
                    vaddq_f64(vld1q_f64(h.add(i + 2)), r1),
                ),
            );
            i += 4;
        }
        let mut sum = (vgetq_lane_f64::<0>(a) + vgetq_lane_f64::<1>(a))
            + (vgetq_lane_f64::<0>(b) + vgetq_lane_f64::<1>(b));
        while i < mid {
            sum += *c.add(i) * (*h.add(i) + *h.add(n - 1 - i));
            i += 1;
        }
        sum + *c.add(mid) * *h.add(mid)
    }
    #[inline(always)]
    pub unsafe fn dot4(c: *const f32, h: *const f32, n: usize) -> f32 {
        let mut a = vdupq_n_f32(0.);
        let mut i = 0;
        while i + 3 < n {
            a = vaddq_f32(a, vmulq_f32(vld1q_f32(c.add(i)), vld1q_f32(h.add(i))));
            i += 4;
        }
        let mut sum = (vgetq_lane_f32::<0>(a) + vgetq_lane_f32::<1>(a))
            + (vgetq_lane_f32::<2>(a) + vgetq_lane_f32::<3>(a));
        while i < n {
            sum += *c.add(i) * *h.add(i);
            i += 1;
        }
        sum
    }
    #[inline(always)]
    pub unsafe fn halfband(
        c: *const f32,
        count: usize,
        h: *const f32,
        n: usize,
        mid: usize,
    ) -> f32 {
        let mut a = vdupq_n_f32(0.);
        let mut j = 0;
        while j + 3 < count {
            let i = 1 + 2 * j;
            let left = vld2q_f32(h.add(i)).0;
            let right = vld2q_f32(h.add(n - 1 - i - 6)).0;
            let right = vcombine_f32(
                vrev64_f32(vget_high_f32(right)),
                vrev64_f32(vget_low_f32(right)),
            );
            a = vaddq_f32(a, vmulq_f32(vld1q_f32(c.add(j)), vaddq_f32(left, right)));
            j += 4;
        }
        let mut y = 0.5 * *h.add(mid)
            + ((vgetq_lane_f32::<0>(a) + vgetq_lane_f32::<1>(a))
                + (vgetq_lane_f32::<2>(a) + vgetq_lane_f32::<3>(a)));
        while j < count {
            let i = 1 + 2 * j;
            y += *c.add(j) * (*h.add(i) + *h.add(n - 1 - i));
            j += 1;
        }
        y
    }
    #[inline(always)]
    pub unsafe fn interpolate(t: *const f64, h: *const f64, out: *mut f64, factor: usize) {
        for s in (0..factor).step_by(2) {
            let mut sum = vdupq_n_f64(0.);
            for k in 0..65 {
                sum = vaddq_f64(
                    sum,
                    vmulq_f64(vld1q_f64(t.add(k * factor + s)), vdupq_n_f64(*h.add(k))),
                );
            }
            vst1q_f64(out.add(s), sum);
        }
    }
}
