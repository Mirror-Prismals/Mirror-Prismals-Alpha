import Foundation
@main struct CodecCheck {
 static func main(){
  do {
   guard let codec=OpusCodec() else{throw OpusCodecError.invalid("libopus unavailable")}
   let input=FileHandle.standardInput.readDataToEndOfFile()
   guard let body=try JSONSerialization.jsonObject(with:input) as? [String:Any] else{throw OpusCodecError.invalid("Invalid input")}
   let result:[String:Any]
   switch body["operation"] as? String {
   case "decode":guard let stream=body["stream"] as? [String:Any] else{throw OpusCodecError.invalid("Stream missing")};result=["audio":try codec.decode(stream)]
   case "encode":guard let audio=body["audio"] as? [[Double]],let quality=body["quality"] as? String else{throw OpusCodecError.invalid("Audio missing")};result=try codec.encode(audio,quality:quality)
   case "roundtrip":guard let stream=body["stream"] as? [String:Any],let quality=body["quality"] as? String else{throw OpusCodecError.invalid("Stream missing")};let audio=try codec.decode(stream);result=["audio":audio,"stream":try codec.encode(audio,quality:quality)]
   default:throw OpusCodecError.invalid("Invalid operation")
   }
   FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject:result,options:[.sortedKeys]))
  }catch{FileHandle.standardError.write(Data("\(error)\n".utf8));exit(1)}
 }
}
