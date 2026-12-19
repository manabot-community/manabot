from rank import d
from main_text import render_decision
assert render_decision(d.capture_json).text == d.text
print('main renderer text identical')
