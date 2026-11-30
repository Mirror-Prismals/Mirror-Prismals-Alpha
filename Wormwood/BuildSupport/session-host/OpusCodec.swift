import Foundation
import CoreFoundation
@_silgen_name("mirror_opus_available") private func opusAvailable() -> Int32
@_silgen_name("mirror_opus_encode") private func opusEncode(_ audio:UnsafePointer<Float>,_ frames:Int32,_ bitrate:Int32,_ bytes:UnsafeMutablePointer<UInt8>,_ capacity:Int32,_ lengths:UnsafeMutablePointer<Int32>,_ count:UnsafeMutablePointer<Int32>,_ skip:UnsafeMutablePointer<Int32>) -> Int32
@_silgen_name("mirror_opus_decode") private func opusDecode(_ bytes:UnsafePointer<UInt8>,_ lengths:UnsafePointer<Int32>,_ count:Int32,_ frames:Int32,_ skip:Int32,_ audio:UnsafeMutablePointer<Float>,_ capacity:Int32) -> Int32

enum OpusCodecError:Error {case invalid(String)}
// Independent blocks deliberately reset codec state. Explicit pre-skip and
// padded packets preserve exactly the requested project frames across peers.
final class OpusCodec {
 init?(){if opusAvailable() != 1{return nil}}
 private func number(_ value:Any?) throws -> Int {
  guard let n=value as? NSNumber,CFGetTypeID(n) != CFBooleanGetTypeID(),n.doubleValue.isFinite,n.doubleValue.rounded()==n.doubleValue,n.doubleValue>=0,n.doubleValue<=Double(Int32.max) else{throw OpusCodecError.invalid("Invalid audio stream number")};return n.intValue
 }
 func decode(_ stream:[String:Any]) throws -> [[Double]] {
  guard try number(stream["v"])==1,stream["codec"] as? String=="opus",try number(stream["sample_rate"])==48000,try number(stream["channels"])==2,let packets=stream["packets"] as? [String] else{throw OpusCodecError.invalid("Invalid Opus stream")}
  let frames=try number(stream["frames"]),skip=try number(stream["skip"])
  guard frames>=1,frames<=2048,skip<=960,packets.count>=1,packets.count<=4,packets.count==(frames+skip+959)/960 else{throw OpusCodecError.invalid("Invalid Opus stream length")}
  var bytes=[UInt8](repeating:0,count:4*4096),lengths=[Int32](repeating:0,count:4)
  for (i,s) in packets.enumerated(){guard !s.isEmpty,s.utf8.count<=5464,let data=Data(base64Encoded:s),!data.isEmpty,data.count<=4096,data.base64EncodedString()==s else{throw OpusCodecError.invalid("Invalid Opus packet")};lengths[i]=Int32(data.count);bytes.replaceSubrange(i*4096..<i*4096+data.count,with:data)}
  var audio=[Float](repeating:0,count:frames*2)
  guard opusDecode(bytes,lengths,Int32(packets.count),Int32(frames),Int32(skip),&audio,Int32(audio.count))==0 else{throw OpusCodecError.invalid("Opus decoding failed")}
  return stride(from:0,to:audio.count,by:2).map{[Double(audio[$0]),Double(audio[$0+1])]}
 }
 func encode(_ audio:[[Double]],quality:String) throws -> [String:Any] {
  guard (1...2048).contains(audio.count),quality=="opus-high"||quality=="opus-economy" else{throw OpusCodecError.invalid("Invalid Opus quality or frame count")}
  var input=[Float]();input.reserveCapacity(audio.count*2)
  for frame in audio{guard frame.count==2,frame.allSatisfy({$0.isFinite&&abs($0)<=16}) else{throw OpusCodecError.invalid("Invalid stereo audio")};input.append(contentsOf:frame.map(Float.init))}
  var bytes=[UInt8](repeating:0,count:4*4096),lengths=[Int32](repeating:0,count:4),count:Int32=0,skip:Int32=0
  guard opusEncode(input,Int32(audio.count),quality=="opus-high" ? 256000:128000,&bytes,Int32(bytes.count),&lengths,&count,&skip)==0 else{throw OpusCodecError.invalid("Opus encoding failed")}
  let packets=(0..<Int(count)).map{i in Data(bytes[i*4096..<i*4096+Int(lengths[i])]).base64EncodedString()}
  return ["v":1,"codec":"opus","sample_rate":48000,"channels":2,"frames":audio.count,"skip":Int(skip),"packets":packets]
 }
}
