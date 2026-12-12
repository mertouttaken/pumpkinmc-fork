# Project Memory

## Phase-end Code Review

Her faz tamamlandığında, o fazın kod değişikliklerini bağımsız inceleme için `gpt-6.2-sol` modeline `xhigh` muhakeme düzeyiyle ver. İncelemede doğruluk, regresyonlar ve test kapsamı değerlendirilsin.

İnceleme sonunda bulunan hataları, regresyon risklerini ve test eksiklerini kullanıcıya bildir. Her bulgu için **YÜKSEK**, **ORTA** veya **DÜŞÜK** tehlike derecesini, dosya ve satır konumunu, etkisini ve düzeltilip düzeltilmediğini yaz. Bulgu yoksa bunu açıkça belirt.

## Phase Completion, Commit, and Push

Her faz tamamen bittikten sonra o fazın değişikliklerini commit et ve GitHub forkuna (`origin`) push et. Commit başlığını İngilizce yaz. Faz sürerken commit veya push yapma.
