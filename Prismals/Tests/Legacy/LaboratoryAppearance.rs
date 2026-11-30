#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn clipping_interpolates_and_preserves_aperture_halfspace(){let p=vec![[-1.,0.,0.,0.,0.,0.],[1.,0.,0.,1.,1.,1.],[0.,1.,0.,0.5,0.5,0.5]];let out=clip(p,[1.,0.,0.],[0.;3]);assert_eq!(out.len(),4);assert!(out.iter().all(|p|p[0]>=0.));assert!(out.iter().any(|p|p[3]==0.5));}
}
