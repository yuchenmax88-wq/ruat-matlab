use ruat::data::{
    ScienceCapture, ScienceCaptureOptions,
    processing_capture::{CaptureProcessingError, CaptureProcessingSeries},
};

const DATA: &str = concat!(
    "head,zero,one,two\n",
    "date,2026/12/14,2026/12/14,2026/12/14\n",
    "time,16:00:00Z,16:00:01Z,16:00:02Z\n",
    "80,\"1e-9999\",2,3\n",
    "5,\"-0.0e-9999\",5,6\n",
);

#[test]
fn strict_processing_never_promotes_a_quoted_underflow_to_an_observed_zero() {
    let archive = ScienceCapture::capture(
        DATA.as_bytes(),
        ScienceCaptureOptions {
            first_row: 4,
            last_row: 5,
            default_offset: None,
            unit: "degC",
            projection: Default::default(),
        },
    )
    .unwrap();
    // Prior archive replay remains exact and accepts the original stored
    // representation of this earlier display input.
    let (raw, _) = archive.replay().unwrap();
    assert_eq!(raw.readings(0).unwrap()[0], Some(0.));
    assert!(matches!(
        CaptureProcessingSeries::from_capture(&archive, 4),
        Err(CaptureProcessingError::SourceNumeric { row: 4, column: 2 })
    ));
    let other = CaptureProcessingSeries::from_capture(&archive, 5).unwrap();
    assert_eq!(other.physical_row(), 5);
    assert_eq!(other.points().len(), 3);
}
