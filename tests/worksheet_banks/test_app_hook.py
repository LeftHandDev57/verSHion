"""Workflow regression only: a local stub is not a model-quality measurement."""
import http.server,json,os,subprocess,tempfile,threading,unittest
from pathlib import Path
from PIL import Image,ImageDraw

ROOT=Path(__file__).resolve().parents[2]
BINARY=ROOT/'target/debug/vershion'

@unittest.skipUnless(BINARY.exists(),'Build the native app first')
class ImageBankHookTests(unittest.TestCase):
    def test_image_import_persists_a_bank_and_trace_in_its_own_store(self):
        requests=[]
        package={'format':'queshion/ditto','formatVersion':'0.1.0','bank':{'name':'Local hook fixture','questions':[{'id':'q1','label':'1','type':'short-answer','stem':'$5/4-3/4$','suggestedAnswer':''}]},'exams':[{'name':'Worksheet','sections':[{'title':'','instructions':'Evaluate each expression.'}],'positions':[{'question':'q1','section':0}]}],'report':{'unconverted':[],'notes':[]}}
        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                requests.append(json.loads(self.rfile.read(int(self.headers['Content-Length']))))
                body=json.dumps({'choices':[{'finish_reason':'stop','message':{'content':json.dumps(package)}}]}).encode()
                self.send_response(200);self.send_header('Content-Type','application/json');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
            def log_message(self,*_):pass
        server=http.server.ThreadingHTTPServer(('127.0.0.1',0),Handler)
        thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start()
        try:
            with tempfile.TemporaryDirectory() as directory:
                out=Path(directory);store=out/'store';store.mkdir()
                page=out/'page.png';im=Image.new('RGB',(400,300),'white');ImageDraw.Draw(im).text((25,25),'1) Evaluate 5/4 - 3/4',fill='black');im.save(page)
                (store/'settings.json').write_text(json.dumps({'ai_provider':'custom','ai_base':f'http://127.0.0.1:{server.server_port}/v1','ai_model':'local-stub','ai_native_tools':True}))
                env={k:v for k,v in os.environ.items() if not k.startswith('VERSHION_') and not k.endswith('API_KEY')}
                env.update(VERSHION_STORE_DIR=str(store),VERSHION_IMPORT_IMAGE=str(page),VERSHION_IMPORT_TRACE=str(out/'trace.json'),VERSHION_BANK_NAME='Isolated worksheet hook',VERSHION_AI_PARALLEL='1')
                p=subprocess.run([str(BINARY)],env=env,capture_output=True,text=True,timeout=20)
                self.assertEqual(p.returncode,0,p.stderr)
                banks=json.loads((store/'banks.json').read_text());trace=json.loads((out/'trace.json').read_text())
                self.assertEqual(len(banks),1);self.assertEqual(banks[0]['name'],'Isolated worksheet hook')
                self.assertEqual(banks[0]['questions'][0]['stem'],'Evaluate each expression.\n\n$5/4-3/4$')
                self.assertEqual(banks[0]['questions'][0]['points'],1.0)
                self.assertEqual(trace['questions'],1);self.assertEqual(trace['pages'][0]['questions'][0]['points'],None)
                self.assertEqual(trace['pages'][0]['figure_runs'],[])
                self.assertEqual(len(requests),1)
                self.assertTrue(requests[0]['messages'][0]['content'][1]['image_url']['url'].startswith('data:image/png;base64,'))
                self.assertFalse((store/'ai-keys.json').exists())
        finally:
            server.shutdown();server.server_close();thread.join(timeout=3)

@unittest.skipUnless(BINARY.exists(), 'Build the native app first')
class PdfBankHookTests(unittest.TestCase):
    """Use synthetic PDF pages and a local service. Never open the normal app store."""

    def run_pdf(self, pages, retry=False):
        prompts = []
        directions = 'Show your work.'
        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                data = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
                page = pages[min(len(prompts), len(pages) - 1)]
                prompts.append(json.dumps(data['messages']))
                if page == 'failure':
                    self.send_error(400, 'This page could not be read')
                    return
                section = {'instructions': directions}
                questions, positions = [], []
                if page in ('question', 'second', 'mixed', 'continuation'):
                    section['inheritedFromPage'] = 1
                    questions.append({'id': 'q1', 'label': '1', 'type': 'short-answer', 'stem': 'Find $2+2$.', 'suggestedAnswer': ''})
                    if page == 'second':
                        questions[0].update(label='2', stem='Find $3+3$.')
                    if page == 'continuation':
                        questions[0].update(label='continued', stem='Give the answer in units.')
                    positions.append({'question': 'q1', 'section': 0})
                package = {
                    'format': 'queshion/ditto', 'formatVersion': '0.1.0',
                    'bank': {'name': 'Local PDF', 'questions': questions},
                    'exams': [{'name': 'Worksheet', 'sections': [section], 'positions': positions}],
                    'report': {'unconverted': ['unreadable'] if page in ('omitted', 'mixed') else [], 'notes': []},
                }
                if page in ('blank', 'unknown'):
                    package['exams'] = []
                if page == 'unknown':
                    del package['report']
                body = json.dumps({'choices': [{'finish_reason': 'stop', 'message': {'content': json.dumps(package)}}]}).encode()
                self.send_response(200)
                self.send_header('Content-Type', 'application/json')
                self.send_header('Content-Length', str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *_):
                pass

        with tempfile.TemporaryDirectory() as directory, http.server.ThreadingHTTPServer(('127.0.0.1', 0), Handler) as server:
            store = Path(directory)
            images = []
            for page in pages:
                image = Image.new('RGB', (360, 240), 'white')
                ImageDraw.Draw(image).text((20, 20), directions if page == 'cover' else '1. Find 2+2.', fill='black')
                images.append(image)
            pdf = store / 'test.pdf'
            images[0].save(pdf, save_all=True, append_images=images[1:])
            settings = {'ai_provider': 'custom', 'ai_base': f'http://127.0.0.1:{server.server_port}/v1',
                        'ai_model': 'local-stub', 'ai_native_tools': True}
            (store / 'settings.json').write_text(json.dumps(settings))
            trace = store / 'trace.json'
            banks = store / 'banks.json'
            env = {k: v for k, v in os.environ.items() if not k.startswith('VERSHION_') and not k.endswith('API_KEY')}
            env.update(VERSHION_STORE_DIR=str(store), VERSHION_IMPORT_PDF=str(pdf), VERSHION_IMPORT_TRACE=str(trace))
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            try:
                result = subprocess.run([str(BINARY)], env=env, capture_output=True, text=True, timeout=35)
                failed = any(page in ('failure', 'omitted', 'mixed', 'unknown') for page in pages)
                self.assertEqual(result.returncode, int(failed), result.stderr)
                self.assertTrue(trace.exists(), result.stderr)
                first_trace = json.loads(trace.read_text())
                saved = json.loads(banks.read_text()) if banks.exists() else []
                if failed:
                    self.assertEqual(saved, [])
                    saved = [json.loads(p.read_text()) for p in (store / 'import-recovery').glob('partial-*.json')]
                if retry:
                    original_prompts = prompts.copy()
                    prompts.clear()
                    pages[-1] = 'second'
                    result = subprocess.run([str(BINARY)], env=env, capture_output=True, text=True, timeout=35)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    live = json.loads(banks.read_text())
                    self.assertEqual(len(live), 1)
                    self.assertEqual(len(live[0]['questions']), 2)
                    return original_prompts, first_trace, saved
                return prompts, first_trace, saved
            finally:
                server.shutdown()
                thread.join(timeout=3)

    def test_pdf_directions_and_partial_results_survive_a_later_page_failure(self):
        prompts, trace, banks = self.run_pdf(['cover', 'question', 'failure'], retry=True)
        self.assertIn('printed on page 1', prompts[1])
        self.assertIn('Show your work.', prompts[1])
        self.assertEqual(trace['questions'], 1)
        self.assertEqual(trace['pages'][0]['questions'], [])
        self.assertIn('error', trace['pages'][2])
        self.assertEqual(len(banks), 1)
        self.assertEqual(len(banks[0]['questions']), 1)
        self.assertIn('Show your work.', banks[0]['questions'][0]['stem'])

    def test_an_omitted_question_is_a_failed_page_even_after_a_successful_reply(self):
        _, trace, banks = self.run_pdf(['cover', 'question', 'omitted'])
        self.assertIn('error', trace['pages'][2])
        self.assertEqual(trace['questions'], 1)
        self.assertEqual(banks[0]['kind'], 'test-parrot-question-bank')
        self.assertEqual(len(banks[0]['questions']), 1)

    def test_a_partial_page_is_recoverable_and_never_marked_complete(self):
        _, trace, banks = self.run_pdf(['cover', 'mixed'])
        self.assertIn('error', trace['pages'][1])
        self.assertEqual(len(banks[0]['questions']), 1)

    def test_a_question_joined_across_pages_counts_as_complete(self):
        _, trace, banks = self.run_pdf(['cover', 'question', 'continuation'])
        self.assertNotIn('error', trace['pages'][2])
        self.assertEqual(trace['pages'][2]['items'][0]['merged_into'], 0)
        self.assertEqual(len(banks[0]['questions']), 1)
        self.assertIn('Give the answer in units.', banks[0]['questions'][0]['stem'])

    def test_unreadable_pdf_preserves_failure_trace_without_an_empty_bank(self):
        _, trace, banks = self.run_pdf(['failure'])
        self.assertIn('error', trace['pages'][0])
        self.assertEqual(trace['questions'], 0)
        self.assertEqual(banks, [])

    def test_an_explicit_blank_page_does_not_block_the_following_questions(self):
        _, trace, banks = self.run_pdf(['blank', 'question'])
        self.assertNotIn('error', trace['pages'][0])
        self.assertEqual(len(banks[0]['questions']), 1)
        self.assertIn('id', banks[0])

    def test_an_empty_reply_without_a_report_is_incomplete(self):
        _, trace, banks = self.run_pdf(['unknown'])
        self.assertIn('error', trace['pages'][0])
        self.assertEqual(banks, [])

    def test_cover_alone_creates_no_bank(self):
        _, trace, banks = self.run_pdf(['cover'])
        self.assertEqual(trace['questions'], 0)
        self.assertEqual(banks, [])


if __name__=='__main__':unittest.main()
