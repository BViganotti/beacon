//! Independent wire-format reference vectors for the route codec.

use beacon_route::{DataPacket, Hello, Rerr, Rrep, Rreq, RoutePacket};

fn u16b(value: u16) -> [u8; 2] {
    value.to_be_bytes()
}

fn u32b(value: u32) -> [u8; 4] {
    value.to_be_bytes()
}

#[test]
fn rreq_matches_a_hand_built_wire_vector() {
    let packet = RoutePacket::Rreq(Rreq {
        origin: 3,
        target: 9,
        origin_seq: 0x0102_0304,
        id: 0x0A0B_0C0D,
        hop_limit: 7,
        cost: 1_234,
        hops: 2,
    });
    let mut expected = vec![1];
    expected.extend_from_slice(&u32b(3));
    expected.extend_from_slice(&u32b(9));
    expected.extend_from_slice(&u32b(0x0102_0304));
    expected.extend_from_slice(&u32b(0x0A0B_0C0D));
    expected.push(7);
    expected.extend_from_slice(&u32b(1_234));
    expected.extend_from_slice(&u16b(2));
    assert_eq!(packet.to_bytes().unwrap(), expected);
    assert_eq!(RoutePacket::decode(&expected).unwrap(), packet);
}

#[test]
fn rrep_matches_a_hand_built_wire_vector() {
    let packet = RoutePacket::Rrep(Rrep {
        origin: 1,
        target: 2,
        target_seq: 3,
        id: 4,
        hops: 5,
        cost: 6,
    });
    let expected = vec![
        2, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 5, 0, 0, 0, 6,
    ];
    assert_eq!(packet.to_bytes().unwrap(), expected);
    let decoded = RoutePacket::decode(&expected).unwrap();
    if let RoutePacket::Rrep(decoded) = decoded {
        assert_eq!(decoded.origin, 1);
        assert_eq!(decoded.target, 2);
        assert_eq!(decoded.target_seq, 3);
        assert_eq!(decoded.id, 4);
        assert_eq!(decoded.hops, 5);
        assert_eq!(decoded.cost, 6);
    } else {
        panic!("wrong kind");
    }
}

#[test]
fn rerr_and_hello_reference_vectors() {
    let rerr = RoutePacket::Rerr(Rerr {
        origin: 7,
        id: 8,
        hop_limit: 9,
        unreachable: vec![(10, 11), (12, 13)],
    });
    let mut expected = vec![3];
    expected.extend_from_slice(&u32b(7));
    expected.extend_from_slice(&u32b(8));
    expected.push(9);
    expected.push(2);
    expected.extend_from_slice(&u32b(10));
    expected.extend_from_slice(&u32b(11));
    expected.extend_from_slice(&u32b(12));
    expected.extend_from_slice(&u32b(13));
    assert_eq!(rerr.to_bytes().unwrap(), expected);
    assert_eq!(RoutePacket::decode(&expected).unwrap(), rerr);

    let hello = RoutePacket::Hello(Hello { origin: 0, seq: 1 });
    assert_eq!(hello.to_bytes().unwrap(), vec![4, 0, 0, 0, 0, 0, 0, 0, 1]);
}

#[test]
fn data_reference_vector_has_exact_header_and_payload() {
    let data = RoutePacket::Data(DataPacket {
        origin: 1,
        target: 2,
        flow: 3,
        seq: 4,
        ttl: 5,
        hops: 6,
        created_tick: 0x0102_0304_0506_0708,
        payload: vec![0xAA, 0xBB],
    });
    let mut expected = vec![5];
    expected.extend_from_slice(&u32b(1));
    expected.extend_from_slice(&u32b(2));
    expected.extend_from_slice(&u32b(3));
    expected.extend_from_slice(&u32b(4));
    expected.push(5);
    expected.extend_from_slice(&u16b(6));
    expected.extend_from_slice(&0x0102_0304_0506_0708u64.to_be_bytes());
    expected.extend_from_slice(&u16b(2));
    expected.extend_from_slice(&[0xAA, 0xBB]);
    assert_eq!(data.to_bytes().unwrap(), expected);
    assert_eq!(RoutePacket::decode(&expected).unwrap(), data);
}
