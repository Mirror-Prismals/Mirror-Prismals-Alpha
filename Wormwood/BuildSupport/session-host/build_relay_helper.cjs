// Build the encrypted relay companion with the bounded optional Opus bridge.
const fs=require('node:fs'),path=require('node:path'),{execFileSync}=require('node:child_process');
module.exports=function buildRelayHelper(output,cache){
 fs.mkdirSync(cache,{recursive:true});
 const object=path.join(cache,'OpusShim.o');
 execFileSync('/usr/bin/clang',['-O2','-Wall','-Wextra','-Werror','-c',path.join(__dirname,'OpusShim.c'),'-o',object],{stdio:'inherit'});
 execFileSync('/usr/bin/xcrun',['swiftc','-O','-parse-as-library','-module-cache-path',cache,path.join(__dirname,'RelayHost.swift'),path.join(__dirname,'OpusCodec.swift'),object,'-o',output],{stdio:'inherit'});
};
