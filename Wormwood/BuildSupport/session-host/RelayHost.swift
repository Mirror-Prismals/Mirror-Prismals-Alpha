// Optional desktop relay companion. Configuration arrives over stdin, not argv.
// Project bytes travel only in AES-GCM envelopes; the relay never receives keys.
import Foundation
import CryptoKit
import Security

enum Failure: Error { case rejected(String) }
func bytes(_ count:Int) throws -> Data {var result=Data(count:count);let status=result.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault,count,$0.baseAddress!) };guard status==errSecSuccess else {throw Failure.rejected("Random generator failed")};return result}
func hex(_ data:Data)->String {data.map{String(format:"%02x",$0)}.joined()}
func unhex(_ text:String)throws->Data {guard text.count==64,text.allSatisfy({$0.isHexDigit}) else {throw Failure.rejected("Invalid key")};var result=Data();var i=text.startIndex;while i<text.endIndex {let n=text.index(i,offsetBy:2);guard let b=UInt8(text[i..<n],radix:16)else{throw Failure.rejected("Invalid key")};result.append(b);i=n};return result}
func aad(_ host:String,_ id:String,_ direction:String)->Data {Data("mirror-sync-v1\n\(host)\n\(id)\n\(direction)".utf8)}
func seal(_ value:Any,key:SymmetricKey,host:String,id:String)throws->String {
 let plain=try JSONSerialization.data(withJSONObject:value,options:[.sortedKeys]);guard plain.count<=1400000 else {throw Failure.rejected("Session exceeds the remote-sync preview limit")}
 let box=try AES.GCM.seal(plain,using:key,authenticating:aad(host,id,"response"));return box.combined!.base64EncodedString()
}
func open(_ packet:String,key:SymmetricKey,host:String,id:String)throws->[String:Any] {
 guard packet.count<=2*1024*1024,let bytes=Data(base64Encoded:packet),bytes.count>=28 else {throw Failure.rejected("Invalid packet")}
 let plain=try AES.GCM.open(AES.GCM.SealedBox(combined:bytes),using:key,authenticating:aad(host,id,"request"));
 guard let object=try JSONSerialization.jsonObject(with:plain) as? [String:Any] else {throw Failure.rejected("Invalid request")};return object
}
final class NoRedirect: NSObject, URLSessionDataDelegate, @unchecked Sendable {
 let limit:Int
 init(limit:Int){self.limit=limit}
 let done=DispatchSemaphore(value:0);var data=Data();var response:HTTPURLResponse?;var error:Error?
 func urlSession(_ session:URLSession,task:URLSessionTask,willPerformHTTPRedirection response:HTTPURLResponse,newRequest request:URLRequest,completionHandler:@escaping @Sendable (URLRequest?)->Void){completionHandler(nil)}
 func urlSession(_ session:URLSession,dataTask:URLSessionDataTask,didReceive response:URLResponse,completionHandler:@escaping @Sendable (URLSession.ResponseDisposition)->Void){self.response=response as? HTTPURLResponse;completionHandler(response.expectedContentLength>limit ? .cancel:.allow)}
 func urlSession(_ session:URLSession,dataTask:URLSessionDataTask,didReceive data:Data){if self.data.count+data.count>limit {dataTask.cancel();return};self.data.append(data)}
 func urlSession(_ session:URLSession,task:URLSessionTask,didCompleteWithError error:Error?){self.error=error;done.signal()}
}
// One bounded delegate session preserves HTTP keep-alive for streaming blocks.
// Network callbacks and waiting are confined to companion control threads.
final class HTTP: NSObject, URLSessionDataDelegate, @unchecked Sendable {
 private let lock=NSLock();private var pending=[Int:NoRedirect]()
 private lazy var session:URLSession={
  let config=URLSessionConfiguration.ephemeral;config.httpShouldSetCookies=false;config.urlCache=nil;config.requestCachePolicy = .reloadIgnoringLocalCacheData
  config.httpMaximumConnectionsPerHost=12
  return URLSession(configuration:config,delegate:self,delegateQueue:nil)
 }()
 private func state(_ task:URLSessionTask)->NoRedirect?{lock.lock();defer{lock.unlock()};return pending[task.taskIdentifier]}
 func urlSession(_ session:URLSession,task:URLSessionTask,willPerformHTTPRedirection response:HTTPURLResponse,newRequest request:URLRequest,completionHandler:@escaping @Sendable(URLRequest?)->Void){completionHandler(nil)}
 func urlSession(_ session:URLSession,dataTask:URLSessionDataTask,didReceive response:URLResponse,completionHandler:@escaping @Sendable(URLSession.ResponseDisposition)->Void){guard let result=state(dataTask) else{completionHandler(.cancel);return};result.response=response as? HTTPURLResponse;completionHandler(response.expectedContentLength>result.limit ? .cancel:.allow)}
 func urlSession(_ session:URLSession,dataTask:URLSessionDataTask,didReceive data:Data){guard let result=state(dataTask) else{return};if result.data.count+data.count>result.limit{dataTask.cancel();return};result.data.append(data)}
 func urlSession(_ session:URLSession,task:URLSessionTask,didCompleteWithError error:Error?){lock.lock();let result=pending.removeValue(forKey:task.taskIdentifier);lock.unlock();result?.error=error;result?.done.signal()}
 func requestData(_ url:URL,method:String="GET",token:String?=nil,body:Any?=nil,limit:Int=2*1024*1024+4096,timeout:Double=12)throws->Data{
  var request=URLRequest(url:url);request.timeoutInterval=timeout;request.httpMethod=method;request.setValue("application/json",forHTTPHeaderField:"Content-Type");if let token{request.setValue("Bearer \(token)",forHTTPHeaderField:"Authorization")};if let data=body as? Data{request.httpBody=data}else if let body{request.httpBody=try JSONSerialization.data(withJSONObject:body)}
  let result=NoRedirect(limit:limit),task=session.dataTask(with:request);lock.lock();pending[task.taskIdentifier]=result;lock.unlock();task.resume()
  guard result.done.wait(timeout:.now()+timeout+1) == .success else{task.cancel();throw Failure.rejected("Network timeout")}
  guard result.error==nil,let response=result.response,(200..<300).contains(response.statusCode) else{throw Failure.rejected("Host connection unavailable")};return result.data
 }
 func request(_ url:URL,method:String="GET",token:String?=nil,body:Any?=nil,timeout:Double=12)throws->[String:Any]{
  let data=try requestData(url,method:method,token:token,body:body,timeout:timeout)
  guard let value=try JSONSerialization.jsonObject(with:data) as? [String:Any] else{throw Failure.rejected("Invalid response")};return value
 }
}
let chunkBytes=512*1024, transferLimit=72*1024*1024
func validID(_ value:String)->Bool {value.count==32&&value.utf8.allSatisfy{($0>=48&&$0<=57)||($0>=97&&$0<=102)}}
func integer(_ value:Any?)->Int? {guard let n=value as? NSNumber,CFGetTypeID(n) != CFBooleanGetTypeID(),n.doubleValue.isFinite,n.doubleValue==Double(n.intValue) else{return nil};return n.intValue}
// The relay carries stereo float32 in little-endian order. Convert only at
// the helper boundary because the local engine endpoint still uses JSON.
enum PackedPCM {
 static func decode(_ stream:[String:Any],rate:Int)throws->[[Double]] {
  guard integer(stream["v"])==1,stream["codec"] as? String=="pcm-f32",
        integer(stream["sample_rate"])==rate,integer(stream["channels"])==2,
        integer(stream["skip"])==0,let frames=integer(stream["frames"]),
        (1...2048).contains(frames),let packets=stream["packets"] as? [String],
        packets.count==1,packets[0].utf8.count==((frames*8+2)/3)*4,
        let data=Data(base64Encoded:packets[0]),data.count==frames*8,
        data.base64EncodedString()==packets[0] else {throw Failure.rejected("Invalid packed PCM")}
  return try data.withUnsafeBytes { (bytes:UnsafeRawBufferPointer) in
   try (0..<frames).map { frame in
    try (0..<2).map { channel in
     let bits=bytes.loadUnaligned(fromByteOffset:(frame*2+channel)*4,as:UInt32.self)
     let sample=Float(bitPattern:UInt32(littleEndian:bits))
     guard sample.isFinite,abs(sample)<=16 else {throw Failure.rejected("Invalid input sample")}
     return Double(sample)
    }
   }
  }
 }

 static func encode(_ audio:[[Double]],rate:Int,frames:Int)throws->[String:Any] {
  guard audio.count==frames else {throw Failure.rejected("Invalid output frame count")}
  var data=Data(capacity:frames*8)
  for frame in audio {
   guard frame.count==2 else {throw Failure.rejected("Stereo output required")}
   for sample in frame {
    let value=Float(sample)
    guard value.isFinite else {throw Failure.rejected("Invalid output sample")}
    var bits=value.bitPattern.littleEndian
    withUnsafeBytes(of:&bits) { data.append(contentsOf:$0) }
   }
  }
  return ["v":1,"codec":"pcm-f32","sample_rate":rate,"channels":2,
          "frames":frames,"skip":0,"packets":[data.base64EncodedString()]]
 }
}
struct Upload {var id:String;var size:Int;var digest:String;var data=Data();var next=0;var expires=Date().addingTimeInterval(600)}
private enum PluginWireAudio {
 case json
 case packedPCM(rate:Int)
 case opus(quality:String)
}
private struct DecodedPluginBlock {
 var body:[String:Any]
 var frames:Int
 var wireAudio:PluginWireAudio
}

final class Transfers {
 var upload:Upload?,download:(id:String,data:Data,expires:Date)?,finished:(id:String,value:[String:Any],expires:Date)?
 let local:URL,token:String,http:HTTP,pluginRelay:Bool
 private static let pluginByteLimit=256*1024
 private static let batchFrameLimit=4096
 private static let batchBlockLimit=4
 private var streamBatch=false
 let opus=OpusCodec()
 init(local:URL,token:String,http:HTTP,pluginRelay:Bool=false){self.local=local;self.token=token;self.http=http;self.pluginRelay=pluginRelay}
 private func decodePluginBlock(_ body:[String:Any])throws->DecodedPluginBlock {
  if body["audio_stream"] == nil {
   guard body["stream_quality"] == nil,let audio=body["audio"] as? [Any],
         (1...2048).contains(audio.count) else {
    throw Failure.rejected("Invalid plug-in audio block")
   }
   return DecodedPluginBlock(body:body,frames:audio.count,wireAudio:.json)
  }
  guard body["audio"] == nil,let stream=body["audio_stream"] as? [String:Any],
        let rate=integer(body["sample_rate"]),(8000...192000).contains(rate),
        let quality=body["stream_quality"] as? String else {
   throw Failure.rejected("Invalid plug-in audio stream")
  }
  let audio:[[Double]]
  let wireAudio:PluginWireAudio
  if quality=="uncompressed" {
   audio=try PackedPCM.decode(stream,rate:rate)
   wireAudio = .packedPCM(rate:rate)
  } else {
   guard rate==48000,quality=="opus-high"||quality=="opus-economy",let opus else {
    throw Failure.rejected("Opus streaming is unavailable")
   }
   audio=try opus.decode(stream)
   wireAudio = .opus(quality:quality)
  }
  var native=body
  native["audio"]=audio
  native.removeValue(forKey:"audio_stream")
  native.removeValue(forKey:"stream_quality")
  return DecodedPluginBlock(body:native,frames:audio.count,wireAudio:wireAudio)
 }

 private func encodePluginReply(_ value:[String:Any],for block:DecodedPluginBlock)throws->[String:Any] {
  guard value["ok"] as? Bool==true else {return value}
  if case .json=block.wireAudio {return value}
  guard let audio=value["audio"] as? [[Double]],audio.count==block.frames else {
   throw Failure.rejected("Invalid plug-in output frame count")
  }
  var reply=value
  switch block.wireAudio {
  case .json: break
  case let .packedPCM(rate):
   reply["audio_stream"]=try PackedPCM.encode(audio,rate:rate,frames:block.frames)
  case let .opus(quality):
   guard let opus else {throw Failure.rejected("Opus streaming is unavailable")}
   reply["audio_stream"]=try opus.encode(audio,quality:quality)
  }
  reply.removeValue(forKey:"audio")
  return reply
 }

 private func callNativePlugin(_ payload:Data)throws->[String:Any] {
  guard payload.count<=Self.pluginByteLimit else {throw Failure.rejected("Plug-in block exceeds limit")}
  let data=try http.requestData(local.appendingPathComponent("plugin-process"),method:"POST",token:token,
                                body:payload,limit:512*1024,timeout:3)
  guard let value=try JSONSerialization.jsonObject(with:data) as? [String:Any] else {
   throw Failure.rejected("Invalid plug-in reply")
  }
  return value
 }

 private func measurePluginStage<T>(_ stage: String, _ operation: () throws -> T) rethrows -> T {
  guard local.host == "127.0.0.1",
        ProcessInfo.processInfo.environment["MIRROR_RELAY_DEVELOPMENT"] == "1",
        ProcessInfo.processInfo.environment["MIRROR_PLUGIN_TIMING"] == "1" else {
   return try operation()
  }
  let start = ProcessInfo.processInfo.systemUptime
  defer { fputs("Mirror plugin timing \(stage) \((ProcessInfo.processInfo.systemUptime-start)*1000)\n", stderr) }
  return try operation()
 }

 func processPlugin(_ body:[String:Any], allowBatch: Bool)throws->[String:Any] {
  let wireData=try JSONSerialization.data(withJSONObject:body)
  guard wireData.count<=Self.pluginByteLimit else {throw Failure.rejected("Plug-in block exceeds limit")}
  guard let untypedBlocks=body["blocks"] else {
   let block=try measurePluginStage("helperDecode") { try decodePluginBlock(body) }
   let nativeData:Data
   if case .json=block.wireAudio {nativeData=wireData}
   else {nativeData=try JSONSerialization.data(withJSONObject:block.body)}
   let value=try callNativePlugin(nativeData)
   return try measurePluginStage("helperEncode") { try encodePluginReply(value,for:block) }
  }

  guard allowBatch,body["audio"]==nil,body["audio_stream"]==nil,body["stream_quality"]==nil,
        let blocks=untypedBlocks as? [[String:Any]],
        (1...Self.batchBlockLimit).contains(blocks.count) else {
   throw Failure.rejected("Plug-in batch is unavailable")
  }
  var decoded:[DecodedPluginBlock]=[]
  var frameCount=0
  try measurePluginStage("helperDecode") {
  for block in blocks {
   guard block["blocks"]==nil else {throw Failure.rejected("Nested plug-in batch")}
   let result=try decodePluginBlock(block)
   frameCount+=result.frames
   guard frameCount<=Self.batchFrameLimit else {throw Failure.rejected("Plug-in batch exceeds frame limit")}
   decoded.append(result)
  }
  }
  // The native session host revalidates revision and sequence for all blocks
  // before it advances DSP. One POST preserves the ordered native transaction.
  var native=body
  native["blocks"]=decoded.map(\.body)
  var value=try callNativePlugin(JSONSerialization.data(withJSONObject:native))
  guard value["ok"] as? Bool==true else {return value}
  guard let replies=value["blocks"] as? [[String:Any]],replies.count==decoded.count else {
   throw Failure.rejected("Invalid plug-in batch response")
  }
  value["blocks"]=try measurePluginStage("helperEncode") {
   try zip(decoded,replies).map { block,reply in
   guard reply["ok"] as? Bool==true,
         let track=block.body["track"] as? String,reply["track"] as? String==track,
         let generation=integer(block.body["generation"]),integer(reply["generation"])==generation,
         let sequence=integer(block.body["sequence"]),integer(reply["sequence"])==sequence,
         let rate=integer(block.body["sample_rate"]),integer(reply["sample_rate"])==rate,
         let frames=reply["audio"] as? [Any],frames.count==block.frames else {
    throw Failure.rejected("Invalid plug-in batch block")
   }
   return try encodePluginReply(reply,for:block)
   }
  }
  return value
 }

 func request(_ input:[String:Any])throws->[String:Any]{
  if let value=upload,value.expires<Date(){upload=nil};if let value=download,value.expires<Date(){download=nil};if let value=finished,value.expires<Date(){finished=nil}
  guard let operation=input["operation"] as? String else {throw Failure.rejected("Invalid operation")}
  let body=input["body"] as? [String:Any] ?? [:]
  switch operation {
  case "plugin-capabilities":
   guard pluginRelay else {return ["ok":true,"enabled":false,"held":true,"max_frames":2048,"transport":"manual-sync-relay","reason":"Low-latency internet plug-in transport is not available. Use a local desktop connection."]}
   streamBatch=false
   var value=try http.request(local.appendingPathComponent("plugin-capabilities"),method:"POST",token:token,body:[:])
   streamBatch=value["ok"] as? Bool==true && value["enabled"] as? Bool==true &&
    integer(value["max_batch_frames"])==Self.batchFrameLimit &&
    integer(value["max_batch_blocks"])==Self.batchBlockLimit
   value["transport"]="encrypted-http-stream"
   value["packed_pcm"]=true
   value["stream_qualities"]=opus == nil ? ["uncompressed"]:["uncompressed","opus-high","opus-economy"]
   if streamBatch {value["stream_batch"]=true}
   else {value.removeValue(forKey:"stream_batch")}
   return value
  case "plugin-process":
   guard pluginRelay else {throw Failure.rejected("Internet plug-in transport is not enabled")}
   return try processPlugin(body, allowBatch: streamBatch)
  case "session","history": return try http.request(local.appendingPathComponent(operation),token:token)
  case "update": return try http.request(local.appendingPathComponent("session-update"),method:"POST",token:token,body:body)
  case "download-start":
   let data=try http.requestData(local.appendingPathComponent("session"),token:token,limit:transferLimit,timeout:45),id=hex(try bytes(16))
   download=(id,data,Date().addingTimeInterval(600));return ["transfer":id,"size":data.count,"chunks":(data.count+chunkBytes-1)/chunkBytes,"digest":hex(Data(SHA256.hash(data:data)))]
  case "download-chunk":
   guard let value=download,body["transfer"] as? String==value.id,let index=integer(body["index"]),index>=0,index<(value.data.count+chunkBytes-1)/chunkBytes else {throw Failure.rejected("Download expired")}
   let start=index*chunkBytes;return ["index":index,"data":value.data.subdata(in:start..<min(start+chunkBytes,value.data.count)).base64EncodedString()]
  case "download-release": if body["transfer"] as? String==download?.id {download=nil};return ["ok":true]
  case "upload-start":
   guard let id=body["transfer"] as? String,validID(id),let size=integer(body["size"]),size>1,size<=transferLimit,let digest=body["digest"] as? String,digest.count==64,digest.utf8.allSatisfy({($0>=48&&$0<=57)||($0>=97&&$0<=102)}) else {throw Failure.rejected("Invalid upload manifest")}
   if let value=upload,value.id==id {guard value.size==size&&value.digest==digest else {throw Failure.rejected("Upload mismatch")};return ["ok":true]}
   guard upload==nil else {throw Failure.rejected("Another upload is in progress")}
   upload=Upload(id:id,size:size,digest:digest);return ["ok":true]
  case "upload-chunk":
   guard var value=upload,body["transfer"] as? String==value.id,let index=integer(body["index"]),index>=0,index<=value.next,let encoded=body["data"] as? String,encoded.count<=(chunkBytes+2)/3*4,let data=Data(base64Encoded:encoded) else {throw Failure.rejected("Invalid upload chunk")}
   let start=index*chunkBytes;guard start<value.size,data.count==min(chunkBytes,value.size-start) else {throw Failure.rejected("Invalid upload length")}
   if index<value.next {guard value.data.subdata(in:start..<start+data.count)==data else {throw Failure.rejected("Upload chunk mismatch")}}
   else {value.data.append(data);value.next+=1;value.expires=Date().addingTimeInterval(600);upload=value}
   return ["ok":true,"next":value.next]
  case "upload-finish":
   if let done=finished,body["transfer"] as? String==done.id {return done.value}
   guard let value=upload,body["transfer"] as? String==value.id,value.data.count==value.size,hex(Data(SHA256.hash(data:value.data)))==value.digest else {throw Failure.rejected("Upload incomplete")}
   guard let document=try JSONSerialization.jsonObject(with:value.data) as? [String:Any] else {throw Failure.rejected("Invalid project")}
   // The existing native revision validator owns the single visible commit.
   let bytes=try http.requestData(local.appendingPathComponent("session-update"),method:"POST",token:token,body:document,timeout:65)
   guard let result=try JSONSerialization.jsonObject(with:bytes) as? [String:Any] else {throw Failure.rejected("Invalid update reply")}
   finished=(value.id,result,Date().addingTimeInterval(600));upload=nil;return result
  case "upload-cancel": if body["transfer"] as? String==upload?.id {upload=nil};return ["ok":true]
  default: throw Failure.rejected("Unsupported operation")
  }
 }
}
// Replay checks and capability negotiation stay on one polling thread. The
// companion may overlap transport and codec work for three independent tracks.
private struct PluginJob: @unchecked Sendable {
 let id: String
 let epoch: String
 let body: [String:Any] // Owned, immutable JSON produced by the authenticated decoder.
}

private func postPluginReply(_ reply: [String:Any], job: PluginJob, base: URL,
                             token: String, key: SymmetricKey, host: String, http: HTTP) throws {
 let packet = try seal(reply, key: key, host: host, id: job.id)
 guard packet.count <= 384 * 1024 else {throw Failure.rejected("Plug-in response exceeds limit")}
 _ = try http.request(base.appendingPathComponent("plugin-responses"), method: "POST",
                      token: token, body: ["id":job.id,"epoch":job.epoch,"packet":packet], timeout: 4)
}

private let rejectedPluginReply = "Desktop plug-in rejected the block. Reconnect before retrying."

private final class PluginWorker: @unchecked Sendable {
 private let queue = DispatchQueue(label: "Mirror encrypted plug-in worker")
 // Both objects are confined to this serial queue.
 private let http: HTTP
 private let processor: Transfers

 init(local: URL, localToken: String) {
  let http = HTTP()
  self.http = http
  processor = Transfers(local: local, token: localToken, http: http, pluginRelay: true)
 }

 func submit(_ job: PluginJob, allowBatch: Bool, base: URL, token: String, key: SymmetricKey,
             host: String, completed: @escaping @Sendable () -> Void) {
  queue.async {
   defer { completed() }
   let reply: [String:Any]
   do {
    reply = ["ok":true,"value":try self.processor.processPlugin(job.body, allowBatch: allowBatch)]
   } catch {
    reply = ["ok":false,"error":rejectedPluginReply]
   }
   // A lost response may already have advanced DSP. Never retry the job.
   try? postPluginReply(reply, job: job, base: base, token: token, key: key, host: host, http: self.http)
  }
 }
}

private final class PluginWorkers: @unchecked Sendable {
 private let condition = NSCondition()
 private let workers: [PluginWorker]
 private var tracks: [String?]

 init(local: URL, localToken: String) {
  workers = (0..<3).map { _ in PluginWorker(local: local, localToken: localToken) }
  tracks = Array(repeating: nil, count: workers.count)
 }

 func waitForCapacity() {
  condition.lock()
  defer { condition.unlock() }
  while !tracks.contains(nil) { condition.wait() }
 }

 func drain() {
  condition.lock()
  defer { condition.unlock() }
  while tracks.contains(where: { $0 != nil }) { condition.wait() }
 }

 func submit(_ job: PluginJob, track: String, allowBatch: Bool, base: URL, token: String,
             key: SymmetricKey, host: String) {
  condition.lock()
  // Only the poller submits. Waiting here keeps a fetched same-track job
  // ahead of anything that could otherwise overtake it.
  while tracks.contains(track) || !tracks.contains(nil) { condition.wait() }
  let slot = tracks.firstIndex(of: nil)!
  tracks[slot] = track
  condition.unlock()
  workers[slot].submit(job, allowBatch: allowBatch, base: base, token: token, key: key, host: host) {
   self.condition.lock()
   self.tracks[slot] = nil
   self.condition.broadcast()
   self.condition.unlock()
  }
 }
}

private func pluginTrack(_ body: [String:Any]) -> String? {
 if let envelope = body["blocks"] {
  guard let blocks = envelope as? [[String:Any]], (1...4).contains(blocks.count),
        let track = blocks.first?["track"] as? String,
        !track.isEmpty, track.utf8.count <= 128,
        blocks.allSatisfy({ $0["track"] as? String == track }) else { return nil }
  return track
 }
 guard let track = body["track"] as? String, !track.isEmpty, track.utf8.count <= 128 else { return nil }
 return track
}

func streamPlugins(base:URL,token:String,key:SymmetricKey,host:String,local:URL,localToken:String,parent:pid_t){
 let http = HTTP()
 let capabilities = Transfers(local: local, token: localToken, http: http, pluginRelay: true)
 let workers = PluginWorkers(local: local, localToken: localToken)
 var failures=0,highest=0,seen=Set<Int>(),epoch=""
 var allowBatch = false
 defer { workers.drain() }
 while failures<6 && parent>1 && getppid()==parent {
  do{
   workers.waitForCapacity()
   guard getppid() == parent else { break }
   let polled=try http.request(base.appendingPathComponent("plugin-poll"),token:token,timeout:12)
   failures=0
   guard let job=polled["request"] as? [String:Any] else{continue}
   guard let id=job["id"] as? String,validID(id),let requestEpoch=job["epoch"] as? String,validID(requestEpoch),let sequence=integer(job["sequence"]),let packet=job["packet"] as? String,packet.count<=384*1024 else{throw Failure.rejected("Invalid plug-in envelope")}
   let input=try open(packet,key:key,host:host,id:id)
   guard input["epoch"] as? String==requestEpoch,integer(input["sequence"])==sequence else{throw Failure.rejected("Invalid plug-in operation")}
   if requestEpoch != epoch {
    workers.drain()
    epoch=requestEpoch;highest=0;seen.removeAll();allowBatch=false
   }
   guard sequence>max(0,highest-256),sequence<=highest+256,!seen.contains(sequence) else{throw Failure.rejected("Replayed plug-in envelope")}
   highest=max(highest,sequence);seen.insert(sequence);seen=Set(seen.filter{$0>highest-256})
   let operation = input["operation"] as? String
   let body = input["body"] as? [String:Any] ?? [:]
   let work = PluginJob(id: id, epoch: requestEpoch, body: body)
   if operation == "plugin-process", let track = pluginTrack(body) {
    workers.submit(work, track: track, allowBatch: allowBatch, base: base, token: token, key: key, host: host)
   } else {
    var reply: [String:Any] = ["ok":false,"error":rejectedPluginReply]
    if operation == "plugin-capabilities" {
     workers.drain()
     allowBatch = false
     if let value = try? capabilities.request(input) {
      allowBatch = value["stream_batch"] as? Bool == true
      reply = ["ok":true,"value":value]
     }
    }
    try postPluginReply(reply, job: work, base: base, token: token, key: key, host: host, http: http)
   }
  }catch{failures+=1;Thread.sleep(forTimeInterval:0.5)}
 }
}
func run() throws {
 guard let line=readLine(),let data=line.data(using:.utf8),let config=try JSONSerialization.jsonObject(with:data) as? [String:String],let relayText=config["relay"],let relay=URL(string:relayText),let localText=config["local"],let local=URL(string:localText),let localToken=config["token"] else {throw Failure.rejected("Missing configuration")}
 let development=ProcessInfo.processInfo.environment["MIRROR_RELAY_DEVELOPMENT"]=="1"
 guard (relay.scheme=="https"&&relay.host=="api.prismals.net"&&relay.path=="") || (development&&relay.scheme=="http"&&relay.host=="127.0.0.1"),local.scheme=="http",local.host=="127.0.0.1",local.path=="",localToken.count==48 else {throw Failure.rejected("Invalid endpoint")}
 let http=HTTP(),secret=try bytes(32),claim=hex(try bytes(32)),key=SymmetricKey(data:secret)
 let transfers=Transfers(local:local,token:localToken,http:http,pluginRelay:false)
 let pluginExperiment=ProcessInfo.processInfo.environment["WORMWOOD_PLUGIN_RELAY_EXPERIMENT"]=="1"
 let parent=getppid()
 let registered=try http.request(relay.appendingPathComponent("api/sync/hosts"),method:"POST",body:["claimHash":hex(Data(SHA256.hash(data:Data(claim.utf8))))])
 guard let host=registered["id"] as? String,host.count==32,let token=registered["token"] as? String,token.count==64 else {throw Failure.rejected("Invalid registration")}
 let base=relay.appendingPathComponent("api/sync/hosts/\(host)")
 defer {_ = try? http.request(base,method:"DELETE",token:token)}
 print("https://mirror.prismals.net/?sync-preview=1#host=\(host)&claim=\(claim)&key=\(hex(secret))");fflush(stdout)
 var failures=0,streamStarted=false
 // Replayed request IDs never execute a document update twice in this process.
 var seen=Set<String>()
 while failures<6 && parent>1 && getppid()==parent {
  do {
   let polled=try http.request(base.appendingPathComponent("poll"),token:token);failures=0
   if !streamStarted,pluginExperiment,polled["pluginRelay"] as? Bool==true {
    streamStarted=true
    Thread.detachNewThread {streamPlugins(base:base,token:token,key:key,host:host,local:local,localToken:localToken,parent:parent)}
   }
   if let job=polled["request"] as? [String:Any],let id=job["id"] as? String,let packet=job["packet"] as? String {
    guard id.count==32,!seen.contains(id),seen.count<10000 else {throw Failure.rejected("Duplicate or exhausted request")};seen.insert(id)
    var reply:[String:Any]
    do {
     let input=try open(packet,key:key,host:host,id:id)
     let value=try transfers.request(input)
     reply=["ok":true,"value":value]
    }catch{if development {fputs("Relay development operation error: \(error)\n",stderr)};reply=["ok":false,"error":"Desktop rejected the request. Refresh before retrying an edit."]}
    let encrypted:String
    do {encrypted=try seal(reply,key:key,host:host,id:id)}catch{encrypted=try seal(["ok":false,"error":"This project exceeds the encrypted-sync preview size limit."],key:key,host:host,id:id)}
    var sent=false
    for attempt in 0..<3 {
     do{_=try http.request(base.appendingPathComponent("responses"),method:"POST",token:token,body:["id":id,"packet":encrypted]);sent=true;break}
     catch{if attempt==2{throw error};Thread.sleep(forTimeInterval:0.3)}
    }
    if !sent {throw Failure.rejected("Response unavailable")}
   }
  }catch{failures+=1}
  Thread.sleep(forTimeInterval:0.7)
 }
}
@main enum RelayMain {static func main(){do {try run()}catch{fputs("Mirror sync companion stopped. Check connection and retry.\n",stderr);exit(1)}}}
