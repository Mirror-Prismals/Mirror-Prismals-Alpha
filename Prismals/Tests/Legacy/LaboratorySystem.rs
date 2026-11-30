#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn portal_mapping_round_trips_and_preserves_height(){let a=[10.,2.,30.];let b=[70.,12.,90.];let p=[10.4,2.5,29.];let q=map_point(p,a,b);assert!(length(sub(map_point(q,b,a),p))<1e-12);assert_eq!(map_direction(map_direction([1.,2.,3.])),[1.,2.,3.]);}
    #[test]fn circular_portal_rejects_frame_and_standing_head(){let c=[0.,1.8,0.];assert!(crossed([0.,2.,-1.],[0.,2.,1.],c,2.));assert!(!crossed([1.4,2.,-1.],[1.4,2.,1.],c,2.));assert!(!crossed([0.,4.,-1.],[0.,4.,1.],c,2.));assert!(!crossed([0.,2.,-2.],[0.,2.,-1.],c,2.));}
    #[test]fn ownership_save_is_repeatable_and_invalid_data_is_retained(){let p=std::env::temp_dir().join(format!("wormwood-lab-save-{}/laboratory.json",std::process::id()));let _=std::fs::remove_file(&p);assert!(!read_gift(&p).unwrap());write_gift(&p).unwrap();assert!(read_gift(&p).unwrap());write_gift(&p).unwrap();std::fs::write(&p,b"invalid").unwrap();assert!(read_gift(&p).is_err());assert_eq!(std::fs::read(&p).unwrap(),b"invalid");std::fs::remove_dir_all(p.parent().unwrap()).unwrap();}
}
