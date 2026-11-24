import sys, unittest
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from summarize import distance, words, quantile, summarize
class Summary(unittest.TestCase):
    def test_quantile(self): self.assertEqual(quantile([10,20,30],.5),20); self.assertEqual(quantile([], .95),None)
    def test_wer(self): self.assertEqual(distance(words('Hello world'),words('hello other world')),1)
    def test_failure(self):
        row=dict(event='benchmark',paced=True,threads=1,text='',decode_steps=0,file='a.wav',peak_rss_kib=100)
        g=summarize([row],{'a.wav':'hello'})[0]
        self.assertEqual(g['valid'],0); self.assertEqual(g['wer'],1); self.assertIsNone(g['final_p50'])
    def test_valid(self):
        r=dict(event='benchmark',paced=True,threads=1,text='HELLO',decode_steps=1,file='a.wav',peak_rss_kib=100,first_partial_ms=200,stop_to_raw_final_ms=50,rtf_compute=.04,process_cpu_ms=25,session_wall_ms=100)
        g=summarize([r],{'a.wav':'hello'})[0]
        self.assertEqual(g['wer'],0); self.assertEqual(g['cpu_core_pct_p50'],25); self.assertEqual(g['final_p95'],50)
if __name__=='__main__': unittest.main()
