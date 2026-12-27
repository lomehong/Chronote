//! Thrift 二进制协议（TBinaryProtocol）的最小编解码，只服务印象笔记 EDAM 接口（技术方案 §30）。
//!
//! 写消息头用严格模式（版本字 + 方法名 + 序号），读兼容严格与非严格两种；结构体按「类型 + 字段号」
//! 逐个读，不认识的字段按类型跳过——EDAM 的结构体有几十个字段，这里只要其中几个。
//! 所有读取都做边界检查，坏数据返回 [`ThriftError`]，不 panic、不 `unsafe`。

use std::fmt;

/// Thrift 的值类型（线上是一个字节）。UTF16 / UTF7 不用。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TType {
    Stop = 0,
    Bool = 2,
    Byte = 3,
    Double = 4,
    I16 = 6,
    I32 = 8,
    I64 = 10,
    String = 11,
    Struct = 12,
    Map = 13,
    Set = 14,
    List = 15,
}

impl TType {
    fn from_byte(byte: u8) -> Result<Self, ThriftError> {
        Ok(match byte {
            0 => TType::Stop,
            2 => TType::Bool,
            3 => TType::Byte,
            4 => TType::Double,
            6 => TType::I16,
            8 => TType::I32,
            10 => TType::I64,
            11 => TType::String,
            12 => TType::Struct,
            13 => TType::Map,
            14 => TType::Set,
            15 => TType::List,
            other => {
                return Err(ThriftError::MalformedType(other));
            }
        })
    }
}

/// 消息类型（严格模式的版本字低 8 位）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageType {
    Call = 1,
    Reply = 2,
    Exception = 3,
}

impl MessageType {
    fn from_byte(byte: u8) -> Result<Self, ThriftError> {
        Ok(match byte {
            1 => MessageType::Call,
            2 => MessageType::Reply,
            3 => MessageType::Exception,
            other => {
                return Err(ThriftError::MalformedMessage(other));
            }
        })
    }
}

const VERSION_1: i32 = 0x8001_0000u32 as i32;
const VERSION_MASK: i32 = 0xFFFF_0000u32 as i32;
const TYPE_MASK: i32 = 0x0000_00FF;

/// 集合元素个数的上限：每个元素至少占一个字节，所以个数不可能超过剩余字节数。
const MAX_COLLECTION: usize = 50_000_000;
/// 跳过嵌套结构的深度上限。
const MAX_SKIP_DEPTH: u8 = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThriftError {
    /// 数据在读完之前就结束了
    Truncated,
    /// 字符串不是合法的 UTF-8
    Utf8,
    /// 长度为负数或大得离谱
    BadLength(i64),
    /// 线上出现了这里不认的类型字节
    MalformedType(u8),
    MalformedMessage(u8),
    /// 消息头的版本字不是 1
    BadVersion(i32),
    /// 嵌套太深
    TooDeep,
}

impl fmt::Display for ThriftError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ThriftError::Truncated => write!(f, "数据不完整"),
            ThriftError::Utf8 => write!(f, "字符串不是合法的 UTF-8"),
            ThriftError::BadLength(len) => write!(f, "长度不对（{len}）"),
            ThriftError::MalformedType(byte) => write!(f, "不认的类型字节（{byte}）"),
            ThriftError::MalformedMessage(byte) => write!(f, "不认的消息类型（{byte}）"),
            ThriftError::BadVersion(version) => write!(f, "不认的协议版本（{version:#x}）"),
            ThriftError::TooDeep => write!(f, "嵌套太深"),
        }
    }
}

impl std::error::Error for ThriftError {}

pub type ThriftResult<T> = Result<T, ThriftError>;

// ---------------------------------------------------------------------------------------------
// 写
// ---------------------------------------------------------------------------------------------

/// 按二进制协议往一个缓冲区里写。每个方法对应「消息头 + 一个参数结构体」。
#[derive(Debug, Default)]
pub struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    pub fn new() -> Writer {
        Writer::default()
    }

    /// 严格模式的消息头：版本字（含消息类型）、方法名、序号。
    pub fn message(&mut self, name: &str, kind: MessageType, seqid: i32) {
        self.i32(VERSION_1 | (kind as i32 & TYPE_MASK));
        self.string(name);
        self.i32(seqid);
    }

    /// 结构体字段的头：类型 + 字段号。
    pub fn field(&mut self, id: i16, ty: TType) {
        self.buf.push(ty as u8);
        self.i16(id);
    }

    /// 结构体结束。
    pub fn stop(&mut self) {
        self.buf.push(TType::Stop as u8);
    }

    pub fn bool(&mut self, value: bool) {
        self.buf.push(u8::from(value));
    }

    pub fn i16(&mut self, value: i16) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    pub fn i32(&mut self, value: i32) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    /// 线上的请求里没有 64 位整数与容器（只有 Token、GUID、过滤条件、分页参数），这几个写法
    /// 只给单测构造合成响应用。
    #[cfg(test)]
    pub fn i64(&mut self, value: i64) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    /// 字符串与二进制是同一种编码：4 字节长度 + 内容。
    pub fn string(&mut self, value: &str) {
        self.binary(value.as_bytes());
    }

    pub fn binary(&mut self, value: &[u8]) {
        // 长度超过 i32 的字符串这里根本构造不出来（方法名、GUID、过滤条件），真遇到了就截在 i32 上限
        self.i32(i32::try_from(value.len()).unwrap_or(i32::MAX));
        self.buf.extend_from_slice(value);
    }

    /// list / set 的头：元素类型 + 个数；元素随后逐个写。
    #[cfg(test)]
    pub fn list(&mut self, elem: TType, len: usize) {
        self.buf.push(elem as u8);
        self.i32(i32::try_from(len).unwrap_or(i32::MAX));
    }

    /// map 的头：键类型 + 值类型 + 个数；键值对随后逐个写。
    #[cfg(test)]
    pub fn map(&mut self, key: TType, value: TType, len: usize) {
        self.buf.push(key as u8);
        self.buf.push(value as u8);
        self.i32(i32::try_from(len).unwrap_or(i32::MAX));
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }
}

// ---------------------------------------------------------------------------------------------
// 读
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageHead {
    pub name: String,
    pub kind: MessageType,
    pub seqid: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldHead {
    pub id: i16,
    pub ty: TType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListHead {
    pub elem: TType,
    pub len: usize,
}

/// 从一段完整的响应体里顺序读。只借用、不拷贝（字符串按 UTF-8 校验后转成 owned）。
pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Reader<'a> {
        Reader { buf, pos: 0 }
    }

    /// 剩余未读的字节数。
    pub fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    fn take(&mut self, len: usize) -> ThriftResult<&'a [u8]> {
        if self.remaining() < len {
            return Err(ThriftError::Truncated);
        }
        let slice = &self.buf[self.pos..self.pos + len];
        self.pos += len;
        Ok(slice)
    }

    pub fn u8(&mut self) -> ThriftResult<u8> {
        Ok(self.take(1)?[0])
    }

    pub fn i16(&mut self) -> ThriftResult<i16> {
        let bytes = self.take(2)?;
        Ok(i16::from_be_bytes([bytes[0], bytes[1]]))
    }

    pub fn i32(&mut self) -> ThriftResult<i32> {
        let bytes = self.take(4)?;
        Ok(i32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub fn i64(&mut self) -> ThriftResult<i64> {
        let bytes = self.take(8)?;
        let mut raw = [0u8; 8];
        raw.copy_from_slice(bytes);
        Ok(i64::from_be_bytes(raw))
    }

    /// Thrift 的 bool 是一个字节，非零即真（官方实现只认 1，这里放宽到非零）。
    /// 要读的字段里没有 bool（它们都按类型跳过），只有单测用。
    #[cfg(test)]
    pub fn boolean(&mut self) -> ThriftResult<bool> {
        Ok(self.u8()? != 0)
    }

    /// 4 字节长度 + 内容；长度为负或超过剩余字节都算坏数据。
    pub fn binary(&mut self) -> ThriftResult<&'a [u8]> {
        let len = self.length()?;
        self.take(len)
    }

    pub fn string(&mut self) -> ThriftResult<String> {
        let bytes = self.binary()?;
        String::from_utf8(bytes.to_vec()).map_err(|_| ThriftError::Utf8)
    }

    /// 长度字段：非负、且不超过剩余字节。
    fn length(&mut self) -> ThriftResult<usize> {
        let raw = i64::from(self.i32()?);
        if raw < 0 {
            return Err(ThriftError::BadLength(raw));
        }
        let len = usize::try_from(raw).map_err(|_| ThriftError::BadLength(raw))?;
        if len > MAX_COLLECTION || len > self.remaining() {
            return Err(ThriftError::BadLength(raw));
        }
        Ok(len)
    }

    /// 消息头：严格（负的版本字）与非严格（正的方法名长度）都认。
    pub fn message(&mut self) -> ThriftResult<MessageHead> {
        let first = self.i32()?;
        if first < 0 {
            if first & VERSION_MASK != VERSION_1 {
                return Err(ThriftError::BadVersion(first));
            }
            let kind = MessageType::from_byte((first & TYPE_MASK) as u8)?;
            let name = self.string()?;
            let seqid = self.i32()?;
            return Ok(MessageHead { name, kind, seqid });
        }
        // 非严格：第一个 i32 是方法名长度，然后是类型字节与序号
        let name_len =
            usize::try_from(first).map_err(|_| ThriftError::BadLength(i64::from(first)))?;
        let name_bytes = self.take(name_len)?;
        let name = String::from_utf8(name_bytes.to_vec()).map_err(|_| ThriftError::Utf8)?;
        let kind = MessageType::from_byte(self.u8()?)?;
        let seqid = self.i32()?;
        Ok(MessageHead { name, kind, seqid })
    }

    /// 结构体的下一个字段头；`ty == Stop` 表示结构体结束。
    pub fn field(&mut self) -> ThriftResult<FieldHead> {
        let ty = TType::from_byte(self.u8()?)?;
        if ty == TType::Stop {
            return Ok(FieldHead { id: 0, ty });
        }
        let id = self.i16()?;
        Ok(FieldHead { id, ty })
    }

    /// list / set 的头：元素类型 + 个数。
    pub fn list(&mut self) -> ThriftResult<ListHead> {
        let elem = TType::from_byte(self.u8()?)?;
        let len = self.length()?;
        Ok(ListHead { elem, len })
    }

    /// map 的头：键类型、值类型、个数。
    pub fn map(&mut self) -> ThriftResult<(TType, TType, usize)> {
        let key = TType::from_byte(self.u8()?)?;
        let value = TType::from_byte(self.u8()?)?;
        let len = self.length()?;
        Ok((key, value, len))
    }

    /// 遍历一个结构体直到结束：每个字段交给 `visit`，返回 `false`（或字段号 / 类型不认识）就按类型跳过。
    pub fn struct_fields(
        &mut self,
        mut visit: impl FnMut(&mut Reader<'a>, FieldHead) -> ThriftResult<bool>,
    ) -> ThriftResult<()> {
        loop {
            let head = self.field()?;
            if head.ty == TType::Stop {
                return Ok(());
            }
            if !visit(self, head)? {
                self.skip(head.ty)?;
            }
        }
    }

    /// 丢掉一个值（包括嵌套的结构体与容器）。
    pub fn skip(&mut self, ty: TType) -> ThriftResult<()> {
        self.skip_inner(ty, 0)
    }

    fn skip_inner(&mut self, ty: TType, depth: u8) -> ThriftResult<()> {
        if depth > MAX_SKIP_DEPTH {
            return Err(ThriftError::TooDeep);
        }
        match ty {
            TType::Stop | TType::Byte | TType::Bool => {
                self.take(1)?;
            }
            TType::Double | TType::I64 => {
                self.take(8)?;
            }
            TType::I16 => {
                self.take(2)?;
            }
            TType::I32 => {
                self.take(4)?;
            }
            TType::String => {
                self.binary()?;
            }
            TType::Struct => loop {
                let head = self.field()?;
                if head.ty == TType::Stop {
                    break;
                }
                self.skip_inner(head.ty, depth + 1)?;
            },
            TType::List | TType::Set => {
                let head = self.list()?;
                for _ in 0..head.len {
                    self.skip_inner(head.elem, depth + 1)?;
                }
            }
            TType::Map => {
                let (key, value, len) = self.map()?;
                for _ in 0..len {
                    self.skip_inner(key, depth + 1)?;
                    self.skip_inner(value, depth + 1)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(
        write: impl FnOnce(&mut Writer),
        read: impl FnOnce(&mut Reader<'_>) -> ThriftResult<()>,
    ) {
        let mut w = Writer::new();
        write(&mut w);
        let bytes = w.into_bytes();
        let mut r = Reader::new(&bytes);
        read(&mut r).expect("read");
        assert_eq!(r.remaining(), 0, "应当正好读完");
    }

    #[test]
    fn scalars_round_trip() {
        round_trip(
            |w| {
                w.bool(true);
                w.bool(false);
                w.i16(-2);
                w.i32(-70000);
                w.i64(-5_000_000_000);
                w.string("印象笔记");
                w.binary(&[0, 255, 7]);
            },
            |r| {
                assert!(r.boolean()?);
                assert!(!r.boolean()?);
                assert_eq!(r.i16()?, -2);
                assert_eq!(r.i32()?, -70000);
                assert_eq!(r.i64()?, -5_000_000_000);
                assert_eq!(r.string()?, "印象笔记");
                assert_eq!(r.binary()?, &[0, 255, 7]);
                Ok(())
            },
        );
    }

    #[test]
    fn strict_message_head_round_trips() {
        round_trip(
            |w| w.message("getNote", MessageType::Call, 42),
            |r| {
                let head = r.message()?;
                assert_eq!(
                    head,
                    MessageHead {
                        name: "getNote".into(),
                        kind: MessageType::Call,
                        seqid: 42
                    }
                );
                Ok(())
            },
        );
    }

    #[test]
    fn non_strict_message_head_is_accepted() {
        let mut w = Writer::new();
        w.string("listNotebooks");
        w.buf.push(MessageType::Reply as u8);
        w.i32(7);
        let bytes = w.into_bytes();
        let head = Reader::new(&bytes).message().expect("non-strict");
        assert_eq!(head.name, "listNotebooks");
        assert_eq!(head.kind, MessageType::Reply);
        assert_eq!(head.seqid, 7);
    }

    #[test]
    fn bad_version_and_unknown_type_are_errors() {
        let mut w = Writer::new();
        w.i32(0x8002_0000u32 as i32);
        w.string("x");
        w.i32(0);
        assert_eq!(
            Reader::new(&w.into_bytes()).message(),
            Err(ThriftError::BadVersion(0x8002_0000u32 as i32))
        );
        assert_eq!(
            Reader::new(&[99]).field(),
            Err(ThriftError::MalformedType(99))
        );
        assert_eq!(
            Reader::new(&[0x80, 0x01, 0x00, 0x09]).message(),
            Err(ThriftError::MalformedMessage(9))
        );
    }

    #[test]
    fn struct_fields_visit_known_and_skip_unknown() {
        round_trip(
            |w| {
                w.field(1, TType::String);
                w.string("甲");
                // 不认识的字段 9：嵌套结构，里面有「结构体列表 + map + 浮点 + 字节集合」
                w.field(9, TType::Struct);
                w.field(3, TType::List);
                w.list(TType::Struct, 1);
                w.field(1, TType::String);
                w.string("x");
                w.stop();
                w.field(1, TType::Map);
                w.map(TType::String, TType::I64, 2);
                w.string("k1");
                w.i64(1);
                w.string("k2");
                w.i64(2);
                w.field(2, TType::Double);
                w.i64(0x3ff0_0000_0000_0000);
                w.field(4, TType::Set);
                w.list(TType::Byte, 3);
                w.buf.extend_from_slice(&[1, 2, 3]);
                w.stop();
                w.field(5, TType::Bool);
                w.bool(true);
                w.stop();
                // 外层结构体之后还有一段：跳过要正好停在边界上
                w.field(2, TType::Double);
                w.i64(0x3ff0_0000_0000_0000);
                w.stop();
            },
            |r| {
                let mut seen_name = String::new();
                r.struct_fields(|r, head| {
                    match (head.id, head.ty) {
                        (1, TType::String) => seen_name = r.string()?,
                        (5, TType::Bool) => assert!(r.boolean()?),
                        _ => return Ok(false),
                    }
                    Ok(true)
                })?;
                assert_eq!(seen_name, "甲");
                let mut after = 0.0f64;
                r.struct_fields(|r, head| {
                    if head.id == 2 && head.ty == TType::Double {
                        after = f64::from_bits(r.i64()? as u64);
                        return Ok(true);
                    }
                    Ok(false)
                })?;
                assert_eq!(after, 1.0);
                Ok(())
            },
        );
    }

    #[test]
    fn wrong_type_for_a_known_field_is_skipped_not_misread() {
        // 线上把字段 1 给成了 i32：回调拒收后应当按 i32 跳过，后面的字段照常
        round_trip(
            |w| {
                w.field(1, TType::I32);
                w.i32(5);
                w.field(2, TType::String);
                w.string("乙");
                w.stop();
            },
            |r| {
                let mut got = String::new();
                r.struct_fields(|r, head| {
                    if head.id == 1 && head.ty == TType::String {
                        got = r.string()?;
                        return Ok(true);
                    }
                    if head.id == 2 && head.ty == TType::String {
                        got = r.string()?;
                        return Ok(true);
                    }
                    Ok(false)
                })?;
                assert_eq!(got, "乙");
                Ok(())
            },
        );
    }

    #[test]
    fn truncated_and_absurd_lengths_are_errors_not_panics() {
        let full: Vec<u8> = {
            let mut w = Writer::new();
            w.field(1, TType::String);
            w.string("hello");
            w.field(2, TType::List);
            w.list(TType::String, 2);
            w.string("a");
            w.string("bc");
            w.stop();
            w.into_bytes()
        };
        for cut in 0..full.len() {
            let mut r = Reader::new(&full[..cut]);
            let outcome = r.struct_fields(|r, head| {
                if head.ty == TType::String {
                    r.string()?;
                    return Ok(true);
                }
                if head.ty == TType::List {
                    let h = r.list()?;
                    for _ in 0..h.len {
                        r.string()?;
                    }
                    return Ok(true);
                }
                Ok(false)
            });
            // 前缀是对齐的合法流：少字节就必须报错（截断，或长度超过剩余字节），不能读出半截值
            assert!(
                matches!(
                    outcome,
                    Err(ThriftError::Truncated) | Err(ThriftError::BadLength(_))
                ),
                "截断到 {cut} 字节：{outcome:?}"
            );
        }
        // 长度为负 / 超过剩余字节
        let mut w = Writer::new();
        w.i32(-1);
        assert_eq!(
            Reader::new(&w.into_bytes()).binary(),
            Err(ThriftError::BadLength(-1))
        );
        let mut w = Writer::new();
        w.i32(1_000_000_000);
        assert_eq!(
            Reader::new(&w.into_bytes()).binary(),
            Err(ThriftError::BadLength(1_000_000_000))
        );
        // 无效 UTF-8
        let mut w = Writer::new();
        w.binary(&[0xff, 0xfe]);
        assert_eq!(
            Reader::new(&w.into_bytes()).string(),
            Err(ThriftError::Utf8)
        );
    }

    #[test]
    fn deeply_nested_values_are_capped() {
        // 129 层单元素 list：超过上限时返回 TooDeep
        let mut w = Writer::new();
        for _ in 0..129 {
            w.list(TType::List, 1);
        }
        w.buf.push(0);
        assert_eq!(
            Reader::new(&w.into_bytes()).skip(TType::List),
            Err(ThriftError::TooDeep)
        );
    }
}
