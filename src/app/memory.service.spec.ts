import { TestBed } from '@angular/core/testing';
import { NgbModalModule } from '@ng-bootstrap/ng-bootstrap';
import { ToastrModule } from 'ngx-toastr';

import { MemoryService } from './memory.service';
import './testing/tauri-stub';

describe('MemoryService', () => {
  let service: MemoryService;

  beforeEach(() => {
    TestBed.configureTestingModule({
      // ErrorService/MemoryService dépendent de ToastrService et NgbModal.
      imports: [NgbModalModule, ToastrModule.forRoot()],
    });
    service = TestBed.inject(MemoryService);
  });

  it('should be created', () => {
    expect(service).toBeTruthy();
  });
});
