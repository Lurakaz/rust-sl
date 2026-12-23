//! Wire vectors for NetworkReader/Writer, Compression and GeneratedNetworkCode.cs.
use crate::{compression::*, messages::*, sync::*, *};

#[test]
fn sized_values_and_borrowing() -> Result<()> {
    let mut w = NetworkWriter::new();
    for s in [None, Some(""), Some("é")] {
        w.write_string(s)?
    }
    for b in [None, Some(&[][..]), Some(&[9, 8][..])] {
        w.write_bytes_and_size(b)?
    }
    let bytes = &[
        0, 0, 1, 0, 3, 0, 0xc3, 0xa9, 0, 0, 0, 0, 1, 0, 0, 0, 3, 0, 0, 0, 9, 8,
    ];
    assert_eq!(w.as_slice(), bytes);
    let mut r = NetworkReader::new(bytes);
    assert_eq!(r.read_string()?, None);
    assert_eq!(r.read_string()?, Some(""));
    let text = r.read_string()?.unwrap();
    assert_eq!(text, "é");
    assert_eq!(text.as_ptr(), bytes[6..].as_ptr());
    assert_eq!(r.read_array_segment_and_size()?, None);
    assert_eq!(r.read_bytes_and_size()?, Some(&[][..]));
    let payload = r.read_array_segment_and_size()?.unwrap();
    assert_eq!(payload.as_ptr(), bytes[20..].as_ptr());
    assert_eq!(r.remaining(), 0);
    Ok(())
}

#[test]
fn limits_and_malformed_input() -> Result<()> {
    let mut w = NetworkWriter::new();
    let s = "é".repeat(32767);
    w.write_string(Some(&s))?;
    assert_eq!(&w.as_slice()[..2], &[255, 255]);
    assert_eq!(w.write_string(Some(&(s + "a"))), Err(Error::LengthLimit));
    assert_eq!(
        NetworkReader::new(&[3, 0, 0xc0, 0x80]).read_string(),
        Err(Error::InvalidUtf8)
    );
    assert_eq!(
        NetworkReader::new(&[1, 0, 0, 1]).read_list::<u8>(),
        Err(Error::LengthLimit)
    );
    assert!(NetworkReader::new(&[0, 0, 0, 1]).read_list::<u8>().is_err());
    assert!(NetworkReader::new(&[255; 4])
        .read_array_segment_and_size()
        .is_err());
    assert!(NetworkReader::new(&[1; 15]).read_guid().is_err());
    assert!(NetworkReader::new(&[1]).read_nullable::<Ray>().is_err());
    assert!(NetworkReader::new(&[]).read_bytes(usize::MAX).is_err());
    assert!(NetworkReader::new(&f64::NAN.to_le_bytes())
        .read_date_time()
        .is_err());
    Ok(())
}

#[test]
fn dotnet_layouts() -> Result<()> {
    let mut w = NetworkWriter::new();
    let guid = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
    let decimal = Decimal {
        flags: 0x80020000,
        hi: 0,
        lo: 12345,
        mid: 0,
    };
    let ticks = 599_263_704_000_000_000; // 1899-12-29 06:00
    let date = DateTime::from_ticks(ticks)?;
    assert_eq!(date.oa_date(), -1.25);
    w.write_guid(guid);
    w.write_decimal(decimal);
    w.write_date_time(date);
    w.write_nullable(Some(0xd800u16))?;
    w.write_nullable::<bool>(None)?;
    w.write_nullable(Some(false))?;
    assert_eq!(
        w.as_slice(),
        &[
            3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15, 0, 0, 2, 128, 0, 0, 0, 0, 0x39,
            0x30, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xf4, 0xbf, 1, 0, 0xd8, 0, 1, 0,
        ]
    );
    let mut r = NetworkReader::new(w.as_slice());
    assert_eq!(r.read_guid()?, guid);
    assert_eq!(r.read_decimal()?, decimal);
    assert_eq!(r.read_date_time()?.ticks(), ticks);
    assert_eq!(r.read_nullable()?, Some(0xd800u16));
    assert_eq!(r.read_nullable::<bool>()?, None);
    assert_eq!(r.read_nullable()?, Some(false));
    Ok(())
}

#[test]
fn lists_and_refs() -> Result<()> {
    let mut w = NetworkWriter::new();
    let reference = NetworkBehaviourRef {
        net_id: 3,
        component_index: 4,
    };
    w.write_network_behaviour(Some(NetworkBehaviourRef {
        net_id: 0,
        ..reference
    }));
    w.write_network_behaviour(Some(reference));
    w.write_array::<u16>(None)?;
    w.write_list(Some(&[0x1234u16, 1]))?;
    assert_eq!(
        w.as_slice(),
        &[0, 0, 0, 0, 3, 0, 0, 0, 4, 255, 255, 255, 255, 2, 0, 0, 0, 0x34, 0x12, 1, 0]
    );
    let mut r = NetworkReader::new(w.as_slice());
    assert_eq!(r.read_network_behaviour()?, None);
    assert_eq!(r.read_network_behaviour()?, Some(reference));
    assert_eq!(r.read_list::<u16>()?, None);
    assert_eq!(r.read_array::<u16>()?, Some(vec![0x1234, 1]));
    Ok(())
}

#[test]
fn var_uint_vectors() -> Result<()> {
    let cases: &[(u64, &[u8])] = &[
        (0, &[0]),
        (240, &[240]),
        (241, &[241, 1]),
        (2287, &[248, 255]),
        (2288, &[249, 0, 0]),
        (2546, &[249, 1, 2]),
        (67823, &[249, 255, 255]),
        (67824, &[250, 240, 8, 1]),
        (16777215, &[250, 255, 255, 255]),
        (16777216, &[251, 0, 0, 0, 1]),
        (u32::MAX as u64, &[251, 255, 255, 255, 255]),
        (1 << 32, &[252, 0, 0, 0, 0, 1]),
        (1 << 40, &[253, 0, 0, 0, 0, 0, 1]),
        (1 << 48, &[254, 0, 0, 0, 0, 0, 0, 1]),
        (1 << 56, &[255, 0, 0, 0, 0, 0, 0, 0, 1]),
        (u64::MAX, &[255; 9]),
    ];
    let mut w = NetworkWriter::new();
    for &(v, bytes) in cases {
        w.reset();
        compress_var_uint(&mut w, v);
        assert_eq!(w.as_slice(), bytes);
        assert_eq!(var_uint_size(v), bytes.len());
        assert_eq!(decompress_var_uint(&mut NetworkReader::new(bytes))?, v);
        for n in 0..bytes.len() {
            assert!(decompress_var_uint(&mut NetworkReader::new(&bytes[..n])).is_err());
        }
    }
    Ok(())
}

#[test]
fn signed_delta_and_precision() -> Result<()> {
    let mut w = NetworkWriter::new();
    for v in [-1, 1, 0, -120, 120, i64::MIN, i64::MAX] {
        let start = w.position();
        compress_var_int(&mut w, v);
        assert_eq!(w.position() - start, var_int_size(v));
        assert_eq!(
            decompress_var_int(&mut NetworkReader::new(&w.as_slice()[start..]))?,
            v
        );
    }
    assert_eq!(&w.as_slice()[..5], &[1, 2, 0, 239, 240]);
    w.reset();
    let last = [i64::MAX, 3, i64::MIN];
    let now = [i64::MIN, 3, i64::MAX];
    compress_delta_vector(&mut w, last, now);
    assert_eq!(w.as_slice(), &[2, 0, 1]);
    assert_eq!(
        decompress_delta_vector(&mut NetworkReader::new(w.as_slice()), last)?,
        now
    );
    assert_eq!(
        scale_vector_to_long([2.5, -3.5, 0.5], 1.)?,
        ([2, -4, 0], true)
    );
    assert_eq!(scale_to_long(f32::INFINITY, 1.)?, (i64::MAX, false));
    assert!(scale_to_float(1, 0.).is_err());
    Ok(())
}

#[test]
fn smallest_three() {
    let identity = [0., 0., 0., 1.];
    assert_eq!(compress_quaternion(identity), 0xdff7_fdff);
    assert_eq!(decompress_quaternion(0), identity);
    for mut q in [[0.5; 4], [0.8, 0.6, 0., 0.], identity] {
        for _ in 0..4 {
            let packed = compress_quaternion(q);
            assert_eq!(packed, compress_quaternion(q.map(|x| -x)));
            let decoded = decompress_quaternion(packed);
            for (a, b) in q.into_iter().zip(decoded) {
                assert!((a - b).abs() < 0.003)
            }
            q.rotate_left(1);
        }
    }
}

#[test]
fn ids_and_rpc_payload() -> Result<()> {
    assert_eq!(stable_hash("Mirror.ReadyMessage"), 1978506556);
    assert_eq!(stable_hash("🦀"), 1794905);
    assert_eq!(ReadyMessage::id(), 40252);
    assert_eq!(SpawnMessage::id(), 16484);
    let msg = RpcMessage {
        net_id: 42,
        component_index: 3,
        function_hash: 0x1234,
        payload: Some(&[5, 6]),
    };
    let mut w = NetworkWriter::new();
    ReadyMessage.pack(&mut w)?;
    msg.pack(&mut w)?;
    assert_eq!(
        w.as_slice(),
        &[0x3c, 0x9d, 0xba, 0x84, 42, 0, 0, 0, 3, 0x34, 0x12, 3, 0, 0, 0, 5, 6]
    );
    let mut r = NetworkReader::new(w.as_slice());
    ReadyMessage::unpack(&mut r)?;
    let parsed = RpcMessage::unpack(&mut r)?;
    assert_eq!(parsed, msg);
    assert_eq!(
        parsed.payload.unwrap().as_ptr(),
        w.as_slice()[15..].as_ptr()
    );
    Ok(())
}

#[test]
fn spawn_layout_and_truncation() -> Result<()> {
    let msg = SpawnMessage {
        net_id: 1,
        is_local_player: true,
        is_owner: false,
        scene_id: 2,
        asset_id: 3,
        position: [1., 2., 3.],
        rotation: [0., 0., 0., 1.],
        scale: [1.; 3],
        payload: Some(&[0xaa]),
    };
    let mut w = NetworkWriter::new();
    msg.write(&mut w)?;
    let bytes = w.as_slice();
    assert_eq!(
        &bytes[..18],
        &[1, 0, 0, 0, 1, 0, 2, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0]
    );
    assert_eq!(&bytes[42..46], &1f32.to_le_bytes());
    assert_eq!(&bytes[58..], &[2, 0, 0, 0, 0xaa]);
    assert_eq!(SpawnMessage::read(&mut NetworkReader::new(bytes))?, msg);
    for n in 0..bytes.len() {
        assert!(SpawnMessage::read(&mut NetworkReader::new(&bytes[..n])).is_err())
    }
    Ok(())
}

#[test]
fn batch_boundaries_and_timestamps() -> Result<()> {
    let mut b = Batcher::new(13);
    b.add_message(&[1, 2], 1.);
    b.add_message(&[3], 2.);
    b.add_message(&[4; 241], 3.);
    b.add_message(&[], 4.);
    let mut w = NetworkWriter::new();
    assert!(b.get_batch(&mut w)?);
    assert_eq!(w.as_slice(), &[0, 0, 0, 0, 0, 0, 240, 63, 2, 1, 2, 1, 3]);
    assert!(b.get_batch(&mut w).is_err());
    let second = b.pop_batch().unwrap();
    assert_eq!(&second[8..10], &[241, 1]);
    let third = b.pop_batch().unwrap();
    assert!(!b.get_batch(&mut w)?);
    let mut u = Unbatcher::new();
    for batch in [w.as_slice(), &second, &third] {
        u.add_batch(batch)?
    }
    assert_eq!(u.batches_count(), 3);
    for (msg, time) in [
        (&[1, 2][..], 1.),
        (&[3][..], 1.),
        (&[4; 241][..], 3.),
        (&[][..], 4.),
    ] {
        assert_eq!(u.get_next_message()?, Some((msg, time)));
    }
    assert_eq!(u.get_next_message()?, None);
    assert_eq!(u.batches_count(), 0);
    assert!(u.add_batch(&[0; 7]).is_err());
    u.add_batch(&[255; 16])?;
    assert!(u.get_next_message().is_err());
    Ok(())
}

#[test]
fn owner_and_observer_masks() -> Result<()> {
    let common = Component {
        dirty: true,
        ..Default::default()
    };
    let components = [
        common,
        Component {
            owner_only: true,
            ..common
        },
        Component {
            client_to_server: true,
            ..common
        },
        Component::default(),
    ];
    assert_eq!(server_dirty_masks(true, &components)?, (15, 13));
    let (mut owner, mut obs) = (NetworkWriter::new(), NetworkWriter::new());
    let mut calls = 0;
    serialize_server(false, &components, &mut owner, &mut obs, |i, w| {
        calls += 1;
        w.write(i as u8)
    })?;
    assert_eq!(calls, 3);
    assert_eq!(owner.as_slice(), &[3, 1, 0, 1, 1]);
    assert_eq!(obs.as_slice(), &[5, 1, 0, 1, 2]);
    let mut r = NetworkReader::new(obs.as_slice());
    assert_eq!(
        read_identity(&mut r, 4, |i, r| {
            assert_eq!(i, r.read_u8()? as usize);
            Ok(())
        })?,
        5
    );
    assert_eq!(r.remaining(), 0);
    let mut many = [Component::default(); 33];
    many[32].dirty = true;
    assert_eq!(server_dirty_masks(false, &many)?, (1, 1));
    Ok(())
}

#[test]
fn component_barrier_and_correction() -> Result<()> {
    let mut w = NetworkWriter::new();
    write_component(&mut w, |w| {
        w.write_bytes(&[42; 300]);
        Ok(())
    })?;
    assert_eq!(w.as_slice()[0], 44);
    let mut r = NetworkReader::new(w.as_slice());
    assert_eq!(read_component(&mut r, |r| r.read_bytes(300))?, &[42; 300]);
    let mut r = NetworkReader::new(w.as_slice());
    assert_eq!(
        read_component(&mut r, |r| r.read_bytes(280)),
        Err(Error::ComponentSize {
            safety: 44,
            consumed: 280
        })
    );
    assert_eq!(r.remaining(), 0);
    assert!(read_component(&mut NetworkReader::new(&[255]), |_| Ok(())).is_err());
    Ok(())
}

#[test]
fn generated_sync_var_layout() -> Result<()> {
    // NetworkRoomPlayer declares readyToBegin (bool), then index (int).
    for initial in [true, false] {
        let mut w = NetworkWriter::new();
        write_component(&mut w, |w| {
            write_sync_objects(w, initial, 0, 0, |_, _| unreachable!())?;
            write_sync_vars(w, initial, 3, 2, |i, w| match i {
                0 => w.write(true),
                1 => w.write(42i32),
                _ => unreachable!(),
            })
        })?;
        if initial {
            assert_eq!(w.as_slice(), &[5, 1, 42, 0, 0, 0]);
        } else {
            assert_eq!(
                w.as_slice(),
                &[20, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 42, 0, 0, 0]
            );
        }
        read_component(&mut NetworkReader::new(w.as_slice()), |r| {
            read_sync_objects(r, initial, 0, |_, _| unreachable!())?;
            read_sync_vars(r, initial, 3, |i, r| {
                if i == 0 {
                    assert!(r.read_bool()?)
                } else {
                    assert_eq!(r.read_i32()?, 42)
                }
                Ok(())
            })
        })?;
    }
    Ok(())
}

#[test]
fn sync_collections() -> Result<()> {
    let mut w = NetworkWriter::new();
    write_snapshot(&mut w, &[(7u8, 0x1234u16)], 2)?;
    let dict = [
        DictionaryOp::Add(7u8, 0x1234u16),
        DictionaryOp::Clear,
        DictionaryOp::Set(3, 4),
        DictionaryOp::Remove(3),
    ];
    write_delta(&mut w, &dict[..1])?;
    write_delta(&mut w, &dict[1..])?;
    assert_eq!(
        w.as_slice(),
        &[
            1, 0, 0, 0, 7, 0x34, 0x12, 2, 0, 0, 0, 1, 0, 0, 0, 0, 7, 0x34, 0x12, 3, 0, 0, 0, 1, 3,
            3, 4, 0, 2, 3
        ]
    );
    let mut r = NetworkReader::new(w.as_slice());
    let (items, mut ahead) = read_snapshot::<(u8, u16)>(&mut r)?;
    assert_eq!(items, [(7, 0x1234)]);
    assert!(read_delta::<DictionaryOp<u8, u16>>(&mut r, &mut ahead)?.is_empty());
    assert_eq!(ahead, 1);
    assert_eq!(
        read_delta::<DictionaryOp<u8, u16>>(&mut r, &mut ahead)?,
        dict[2..]
    );
    assert_eq!(ahead, 0);
    w.reset();
    let list = [
        ListOp::Add(8u8),
        ListOp::Clear,
        ListOp::Insert(0, 9),
        ListOp::Set(0, 10),
        ListOp::RemoveAt(0),
    ];
    let set = [SetOp::Add(5u8), SetOp::Remove(5), SetOp::Clear];
    write_delta(&mut w, &list)?;
    write_delta(&mut w, &set)?;
    assert_eq!(
        w.as_slice(),
        &[
            5, 0, 0, 0, 0, 8, 1, 2, 0, 0, 0, 0, 9, 4, 0, 0, 0, 0, 10, 3, 0, 0, 0, 0, 3, 0, 0, 0, 0,
            5, 2, 5, 1
        ]
    );
    let mut r = NetworkReader::new(w.as_slice());
    assert_eq!(read_delta::<ListOp<u8>>(&mut r, &mut ahead)?, list);
    assert_eq!(read_delta::<SortedSetOp<u8>>(&mut r, &mut ahead)?, set);
    assert!(NetworkReader::new(&[5]).read::<ListOp<u8>>().is_err());
    Ok(())
}

#[test]
fn unity_types_and_nullable_arrays() -> Result<()> {
    let rect = Rect {
        position: [1., 2.],
        size: [3., 4.],
    };
    let plane = Plane {
        normal: [0., 1., 0.],
        distance: -7.,
    };
    let ray = Ray {
        origin: [1., 0., 1.],
        direction: [0., 0., 1.],
    };
    let matrix: Matrix4x4 =
        std::array::from_fn(|col| std::array::from_fn(|row| (4 * col + row) as f32));
    let sprite = Sprite {
        texture: Texture2D {
            width: 1,
            height: 1,
            pixels: &[1, 2, 3, 4],
        },
        rect,
        pivot: [0.5, 0.5],
    };
    let mut w = NetworkWriter::new();
    w.write_matrix4x4(matrix);
    for (i, bytes) in w.as_slice().as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(*bytes, (i as f32).to_le_bytes());
    }
    w.write_array(Some(&[None, Some(plane)]))?;
    w.write_nullable(Some(ray))?;
    w.write_sprite(Some(sprite))?;
    w.write_texture_2d(None)?;
    let mut r = NetworkReader::new(w.as_slice());
    assert_eq!(r.read_matrix4x4()?, matrix);
    assert_eq!(
        r.read_array::<Option<Plane>>()?,
        Some(vec![None, Some(plane)])
    );
    assert_eq!(r.read_nullable::<Ray>()?, Some(ray));
    assert_eq!(r.read_sprite()?, Some(sprite));
    assert_eq!(r.read_texture_2d()?, None);
    assert_eq!(r.remaining(), 0);
    Ok(())
}

#[test]
fn built_in_message_bodies() -> Result<()> {
    macro_rules! body {
        ($name:ident, $msg:expr, $bytes:expr) => {{
            let mut w = NetworkWriter::new();
            let msg = $msg;
            msg.write(&mut w)?;
            let expected: &[u8] = &$bytes;
            assert_eq!(w.as_slice(), expected);
            let mut r = NetworkReader::new(expected);
            assert_eq!($name::read(&mut r)?, msg);
            assert_eq!(r.remaining(), 0);
        }};
    }
    body!(TimeSnapshotMessage, TimeSnapshotMessage, []);
    body!(NotReadyMessage, NotReadyMessage, []);
    body!(AddPlayerMessage, AddPlayerMessage, []);
    body!(ObjectSpawnStartedMessage, ObjectSpawnStartedMessage, []);
    body!(ObjectSpawnFinishedMessage, ObjectSpawnFinishedMessage, []);
    body!(
        SceneMessage,
        SceneMessage {
            scene_name: Some("a"),
            scene_operation: SceneOperation::UnloadAdditive,
            custom_handling: true
        },
        [2, 0, 97, 2, 1]
    );
    body!(
        CommandMessage,
        CommandMessage {
            net_id: 1,
            component_index: 2,
            function_hash: 3,
            payload: None
        },
        [1, 0, 0, 0, 2, 3, 0, 0, 0, 0, 0]
    );
    body!(
        ChangeOwnerMessage,
        ChangeOwnerMessage {
            net_id: 2,
            is_owner: true,
            is_local_player: false
        },
        [2, 0, 0, 0, 1, 0]
    );
    body!(
        ObjectDestroyMessage,
        ObjectDestroyMessage { net_id: 1 },
        [1, 0, 0, 0]
    );
    body!(
        ObjectHideMessage,
        ObjectHideMessage { net_id: 2 },
        [2, 0, 0, 0]
    );
    body!(
        EntityStateMessage,
        EntityStateMessage {
            net_id: 3,
            payload: Some(&[])
        },
        [3, 0, 0, 0, 1, 0, 0, 0]
    );
    body!(
        NetworkPingMessage,
        NetworkPingMessage { local_time: 1. },
        1f64.to_le_bytes()
    );
    body!(
        NetworkPongMessage,
        NetworkPongMessage { local_time: 2. },
        2f64.to_le_bytes()
    );
    Ok(())
}
