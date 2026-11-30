#!/usr/bin/env python3
"""Exercise durable revisions through the real native sync-only host."""
import json, os, re, shutil, subprocess, tempfile, time, urllib.request
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
with tempfile.TemporaryDirectory(prefix='mirror-history-check-') as temporary:
    folder=Path(temporary);project=folder/'project.wormwood'
    shutil.copyfile(ROOT/'output/session-host/test-session.wormwood',project)
    def start():
        log=(folder/'host.log').open('w')
        process=subprocess.Popen([str(ROOT/'target/release/wormwood'),'--session-sync-host',str(project),'--seconds','60'],stdout=log,stderr=log,env=dict(os.environ,WORMWOOD_REMOTE_PORT='18749',WORMWOOD_OUTPUT_ROOT=str(folder/'output')))
        for _ in range(150):
            match=re.search(r'/#([a-f0-9]{48})',(folder/'host.log').read_text())
            if match:return process,log,match[1]
            if process.poll() is not None:raise RuntimeError((folder/'host.log').read_text())
            time.sleep(.1)
        raise RuntimeError('Host did not start')
    def request(path,body=None):
        data=None if body is None else json.dumps(body).encode()
        req=urllib.request.Request('http://127.0.0.1:18749'+path,data=data,headers={'Authorization':'Bearer '+token,'Content-Type':'application/json'})
        return json.loads(urllib.request.urlopen(req,timeout=4).read())
    process,log,token=start()
    try:
        first=request('/session');assert first['revision']==0
        edited=json.loads(json.dumps(first['project']));edited['tracks']['host-midi']['name']='Saved browser edit'
        update={'session_id':first['session_id'],'revision':0,'project':edited}
        assert request('/session-update',dict(update,session_id='other-session'))['ok'] is False
        assert request('/session-update',update)['revision']==1
        assert request('/session-update',update)['ok'] is False
        assert len(request('/history')['history'])==2
        assert 'project' not in request('/history')
        invalid_project=json.loads(json.dumps(edited));invalid_project['zero']=-1
        invalid=dict(update,revision=1,project=invalid_project)
        assert request('/session-update',invalid)['ok'] is False
        assert request('/session')['revision']==1
        # Abrupt process loss must not lose an acknowledged accepted revision.
        process.kill();process.wait();log.close()
        process,log,token=start()
        resumed=request('/session');assert resumed['revision']==1
        assert resumed['project']==edited
        restore={'session_id':resumed['session_id'],'revision':1,'restore_revision':0}
        assert request('/session-update',restore)['revision']==2
        assert request('/session')['project']==first['project']
        assert len(request('/history')['history'])==3
        assert json.loads(project.read_text())==first['project'],'CLI keeps the original file'
        process.kill();process.wait();log.close()
        # Desktop changes between hosting runs become a revision too.
        external=json.loads(json.dumps(first['project']));external['tracks']['host-midi']['name']='Desktop changes'
        project.write_text(json.dumps(external));process,log,token=start()
        resumed=request('/session');assert resumed['revision']==3 and resumed['project']==external
        report={'restart_preserves_accepted_edits':True,'stale_rejected':True,'wrong_session_rejected':True,'invalid_project_rejected':True,'restore_appends_revision':True,'external_edit_preserved':True,'original_file_preserved':True,'final_revision':3}
        print(json.dumps(report));(ROOT/'output/session-host/history-check.json').write_text(json.dumps(report,indent=2))
    finally:
        if process.poll() is None:process.terminate();process.wait(timeout=8)
        log.close()
