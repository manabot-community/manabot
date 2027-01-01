import json
import tempfile
from pathlib import Path
from fastapi.testclient import TestClient
from managym.academy import server, trace
from managym.academy.deck_pools import _pools_from_corpus_file, _locate_or_fetch_trophy_corpus, set_deck_pools
from managym.academy.opponent import build_policy_registry, set_policy_registry
from tests.academy.test_hosted_play import _StubRecommendedPolicy
from tests.academy.socket_messages import settled_message
set_deck_pools(_pools_from_corpus_file(_locate_or_fetch_trophy_corpus(),only_splits=('held_out',)))
set_policy_registry(build_policy_registry(policies={'manabot':_StubRecommendedPolicy()},discover=False))
with tempfile.TemporaryDirectory() as directory:
    trace.TRACES_DIR=Path(directory)
    game=json.loads(Path('.lf/scratch/game.json').read_text())
    hero=game['config']['deck_import']['hero']
    assert '7 Island\n' in hero['source'] and '8 Swamp\n' in hero['source']
    assert game['config']['villain_deck']=='pool:held-out'
    for opponent in ('pool:held-out','mirror'):
        game['config']['villain_deck']=opponent
        with TestClient(server.app).websocket_connect('/ws/play') as ws:
            ws.send_json(game)
            response=settled_message(ws)
            assert response['type']=='observation', str(response)[:350]
            print(opponent, response['type'], response['setup']['hero_deck'],response['setup'].get('villain_deck_pool'))
            assert response['setup']['hero_deck']==hero['name']
        server.evict_game(response['game'],'test_cleanup')
